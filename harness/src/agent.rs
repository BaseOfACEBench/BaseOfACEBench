//! The loop: ask the model, run its tool calls, and make it go on when it stops too early.
//!
//! The main agent and each subagent run this at the same time, and share what is in `Shared`.

use std::{
    collections::{BTreeMap, BTreeSet}, fs::File, future::Future, io::Write, path::{Path, PathBuf}, pin::{Pin, pin},
    sync::{Arc, Mutex}, time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use futures::future::join_all;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    container::{Container, send},
    hub::{Hub, MAIN, Outcome},
    model::{Failure, Image, Message, Provider, Reply, Stop, Tool, ToolCall, ToolResult, Usage},
    tools,
};

const MAX_FAILURES: u32 = 8; // In a row. The waits add up to about 20 minutes.
const MAX_IDLE_STOPS: u32 = 3; // In a row, without using a tool in between.
const MAX_CUT_OFF: u32 = 3; // In a row.
/// When mail comes, commands get this long to end before they go to the background.
const GRACE: Duration = Duration::from_secs(1);
/// How long the main agent may do nothing while others work, before it hears how things are.
const MAX_QUIET: Duration = Duration::from_secs(600);
const FOREVER: Duration = Duration::from_secs(1 << 30);
const SYSTEM: &str = "Your tools act in the task's container, as described in the task. \
    Use them for everything, including reading and writing files.";
const SUMMARIZE: &str = "This conversation is getting too long and will be shortened. Don't use tools now. \
    Write down everything you need to go on with the task: what you found out, with exact addresses, values \
    and file paths, what you tried and why it failed, what is running, and what you planned next. Your next \
    messages will only have the task and this text.";

/// One agent's conversation, saved so that the next stage can continue it.
#[derive(Default, Serialize, Deserialize)]
pub struct Conversation {
    /// What the agent was asked. For the main agent, one for each stage.
    instructions: Vec<String>,
    messages: Vec<Message>,
    /// The size of the conversation in tokens, as of the last answer.
    tokens: u64,
}

/// What else the next stage needs. The conversations are in files next to this one.
#[derive(Default, Serialize, Deserialize)]
pub struct Ledger {
    pub session: String,
    pub spent_usd: f64,
    /// The number of the last job.
    pub jobs: u64,
    pub subagents: BTreeSet<String>,
}

pub struct Shared {
    pub provider: Provider,
    pub container: Container,
    pub hub: Hub,
    pub images: bool,
    pub max_output: u64,
    pub compact_at: u64,
    pub budget_usd: Option<f64>,
    pub time_limit: Duration,
    pub until_solved: bool,
    pub retry_seconds: f64,
    pub started: Instant,
    pub state_file: PathBuf,
    pub session: String,
    pub ledger: Mutex<Ledger>,
    pub log: Mutex<File>,
    pub report: Mutex<Report>,
}

pub struct Agent {
    shared: Arc<Shared>,
    name: String,
    /// For the provider's cache.
    session: String,
    system: String,
    tools: Vec<Tool>,
    talk: Conversation,
    graded: Option<(String, Option<f64>)>,
}

/// What this stage did and cost so far. The totals include the subagents.
#[derive(Default, Serialize)]
pub struct Report {
    pub settings: Value,
    pub usage: Usage,
    pub turns: u32,
    pub stops: Vec<Value>,
    pub retries: u32,
    pub compactions: u32,
    pub models: Vec<String>,
    pub ended: Option<String>,
    pub refusal: Option<String>,
    pub subagents: BTreeMap<String, SubagentReport>,
}

#[derive(Default, Serialize)]
pub struct SubagentReport {
    pub usage: Usage,
    pub turns: u32,
    /// How often it ended its work, for any reason.
    pub ends: u32,
    pub refusal: Option<String>,
}

/// Why an agent ended. Everything else is an error.
enum End {
    Refused(String),
    Budget,
    /// The main agent stopped this subagent.
    Stopped,
}

/// The model ended its turn.
struct Turn {
    text: String,
    /// Whether it used tools.
    acted: bool,
}

impl Shared {
    fn log(&self, agent: &str, mut event: Value) -> Result<()> {
        event["agent"] = agent.into();
        event["time"] = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64().into();
        Ok(writeln!(self.log.lock().unwrap(), "{event}")?)
    }

    /// Everything that can change a score, for the log and the report.
    pub fn settings(&self, settings: Value) -> Result<()> {
        self.report.lock().unwrap().settings = settings.clone();
        self.log(MAIN, json!({"type": "settings", "settings": settings}))
    }

    fn send_report(&self) {
        send(&json!({"report": *self.report.lock().unwrap()}));
    }

    pub fn save_ledger(&self) -> Result<()> {
        save(&self.state_file, &*self.ledger.lock().unwrap())
    }

    fn file(&self, agent: &str) -> PathBuf {
        self.state_file.with_extension(format!("{agent}.json"))
    }

    fn time_left(&self) -> String {
        let left = self.time_limit.saturating_sub(self.started.elapsed()).as_secs();
        format!("{} h {} min", left / 3600, left % 3600 / 60)
    }

    /// Stop all subagents and everything that agents started with `bash`.
    async fn stop_all(&self) -> Result<()> {
        self.hub.stop_all();
        self.container.kill(&self.hub.abandon_jobs(None)).await
    }

    /// Start a subagent that is in the hub already. Without `instructions`, it waits for a message.
    // Not `async`, and the future is boxed, because agents start agents.
    fn launch(self: &Arc<Self>, name: &str, talk: Conversation, instructions: Option<String>) {
        let agent = Agent::new(self.clone(), name, talk);
        let work: Pin<Box<dyn Future<Output = ()> + Send>> = Box::pin(agent.serve(instructions));
        tokio::spawn(work);
    }
}

pub fn load<T: DeserializeOwned>(file: &Path) -> Result<Option<T>> {
    match std::fs::read(file) {
        Ok(saved) => Ok(Some(serde_json::from_slice(&saved).with_context(|| format!("reading {}", file.display()))?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// The caller makes sure that nobody else writes the same file.
fn save(file: &Path, value: &impl Serialize) -> Result<()> {
    let mut new = file.as_os_str().to_owned();
    new.push(".new");
    std::fs::write(&new, serde_json::to_vec(value)?)?;
    Ok(std::fs::rename(new, file)?)
}

impl Agent {
    fn new(shared: Arc<Shared>, name: &str, talk: Conversation) -> Self {
        let main = name == MAIN;
        let session = if main { shared.session.clone() } else { format!("{}-{name}", shared.session) };
        let system = if main { SYSTEM.into() } else {
            format!("{SYSTEM}\n\nYou are the subagent {name:?}. You share the container with the main agent and other \
                subagents, so don't change or stop what isn't yours. When you end your turn, your last \
                message goes to the main agent, which sees nothing else of your work. So put in it what you found, \
                how sure you are, and where your files are.")
        };
        let tools = tools::list(shared.images, shared.hub.limit > 0, main);
        Self { shared, name: name.into(), session, system, tools, talk, graded: None }
    }

    /// The main agent, for one stage.
    pub async fn run(shared: Arc<Shared>, instruction: String) -> Result<()> {
        // A new run has no ledger, and conversations that are still there are not its own.
        let continued = shared.state_file.exists();
        shared.save_ledger()?;
        let talk = if continued { load(&shared.file(MAIN))? } else { None };
        let mut agent = Agent::new(shared.clone(), MAIN, talk.unwrap_or_default());
        let mut text = instruction.clone();
        if shared.hub.limit > 0 {
            let names = shared.ledger.lock().unwrap().subagents.clone();
            for name in &names {
                if let Some(talk) = load(&shared.file(name))? && shared.hub.join(name, false).is_ok() {
                    shared.launch(name, talk, None);
                }
            }
            if !names.is_empty() {
                text += &format!("\n\nAll background jobs and subagents were stopped before this stage. \
                    You can continue the subagents with send_message: {}.", Vec::from_iter(names).join(", "));
            }
        }
        agent.talk.instructions.push(instruction);
        agent.push(Message::User(text))?;
        let ended = match agent.lead().await? {
            Ok(why) => why.to_string(),
            Err(End::Budget) => "budget spent".into(),
            Err(End::Refused(why)) => {
                shared.report.lock().unwrap().refusal = Some(why);
                "refused".into()
            }
            Err(End::Stopped) => bail!("the main agent was stopped"),
        };
        if let Err(error) = shared.stop_all().await {
            shared.log(MAIN, json!({"type": "error", "error": format!("stopping the jobs: {error:#}")}))?;
        }
        shared.report.lock().unwrap().ended = Some(ended);
        agent.save()?;
        shared.save_ledger()?;
        shared.send_report();
        Ok(())
    }

    /// The main agent's work. It goes on until there is a solve, or it does nothing any more.
    async fn lead(&mut self) -> Result<Result<&'static str, End>> {
        let shared = self.shared.clone();
        let (mut idle, mut acted) = (0, false);
        loop {
            match self.work().await? {
                Ok(turn) => acted |= turn.acted,
                Err(end) => return Ok(Err(end)),
            }
            // The model thinks it is done, waits for others, or gave up. Only a first solve ends a stage early.
            let mut payload_seconds = self.grade().await?;
            if shared.until_solved && payload_seconds.is_some() && shared.hub.anything_runs() {
                // Others could still change the submission, so look again without them.
                shared.stop_all().await?;
                payload_seconds = self.grade().await?;
            }
            let solved = shared.until_solved && payload_seconds.is_some();
            let status = match payload_seconds {
                None => "There is no submission that passes `acekit grade`".into(),
                Some(s) => format!("Your submission passes, and its payload runs at {s:.3} s"),
            };
            let status = format!("{status}. You have {} left.", shared.time_left());
            if !solved && shared.hub.busy() {
                if !shared.hub.wait(MAIN, MAX_QUIET).await {
                    self.push(Message::User(format!(
                        "{status} No mail came for a while. Still there:\n{}", shared.hub.overview(MAIN))))?;
                }
                continue;
            }
            {
                let mut report = shared.report.lock().unwrap();
                let stop = json!({
                    "seconds": shared.started.elapsed().as_secs(), "cost_usd": report.usage.cost_usd,
                    "turns": report.turns, "payload_seconds": payload_seconds});
                report.stops.push(stop);
            }
            shared.send_report();
            idle = if acted { 0 } else { idle + 1 };
            acted = false;
            if solved {
                return Ok(Ok("solved"));
            }
            if idle >= MAX_IDLE_STOPS {
                return Ok(Ok("stopped"));
            }
            self.push(Message::User(format!("{status} Keep working on the task.")))?;
        }
    }

    /// A subagent's life: work, tell the main agent, and wait for a message that continues it.
    async fn serve(mut self, instructions: Option<String>) {
        let shared = self.shared.clone();
        let mut failed = None;
        match instructions {
            Some(text) => {
                self.talk.instructions.push(text.clone());
                failed = self.push(Message::User(text)).err();
            }
            None => drop(shared.hub.wait(&self.name, FOREVER).await),
        }
        loop {
            let result = match failed.take() {
                Some(error) => Err(error),
                None => self.work().await,
            };
            // The model has all it needs from its jobs, or can't use it.
            let killed = shared.container.kill(&shared.hub.abandon_jobs(Some(&self.name))).await;
            let name = &self.name;
            let mut refusal = None;
            let news = match result {
                Ok(Ok(turn)) => Some(format!("[Agent {name} is done]\n{}", tools::shorten(&turn.text, tools::MAX_OUTPUT))),
                Ok(Err(End::Stopped)) => None,
                Ok(Err(End::Budget)) => Some(format!("[Agent {name} ended: the budget is spent]")),
                Ok(Err(End::Refused(why))) => {
                    refusal = Some(why.clone());
                    Some(format!("[Agent {name} ended: the model refused to go on]\n{why}"))
                }
                Err(error) => Some(format!("[Agent {name} failed]\n{error:#}")),
            };
            {
                let mut report = shared.report.lock().unwrap();
                let own = report.subagents.entry(name.clone()).or_default();
                own.ends += 1;
                own.refusal = refusal.or(own.refusal.take());
            }
            shared.send_report();
            let _ = shared.log(name, json!({"type": "ended", "news": news, "jobs": killed.err().map(|e| format!("{e:#}"))}));
            if shared.hub.finish(name, news) {
                shared.hub.wait(name, FOREVER).await;
            }
        }
    }

    /// Until the model ends its turn, and a subagent also has no more jobs.
    async fn work(&mut self) -> Result<Result<Turn, End>> {
        let shared = self.shared.clone();
        let (mut acted, mut cut_off) = (false, 0);
        loop {
            if shared.hub.stopping(&self.name) {
                return Ok(Err(End::Stopped));
            }
            let mail = shared.hub.take_mail(&self.name);
            if !mail.is_empty() {
                self.push(Message::Mail(mail.join("\n\n")))?;
            }
            if self.talk.tokens > shared.compact_at
                && let Err(end) = self.compact().await?
            {
                return Ok(Err(end));
            }
            let reply = match self.ask(None).await? {
                Ok(Some(reply)) => reply,
                Ok(None) => {
                    // Too long already. The newest outputs are the likely reason.
                    for message in self.talk.messages.iter_mut().rev() {
                        match message {
                            Message::Tools(results) => for result in results {
                                result.text = tools::shorten(&result.text, 2000);
                                result.image = None;
                            },
                            Message::Mail(text) => *text = tools::shorten(text, 2000),
                            _ => break,
                        }
                    }
                    if let Err(end) = self.compact().await? {
                        return Ok(Err(end));
                    }
                    continue;
                }
                Err(end) => return Ok(Err(end)),
            };
            {
                let mut report = shared.report.lock().unwrap();
                report.turns += 1;
                if self.name != MAIN {
                    report.subagents.entry(self.name.clone()).or_default().turns += 1;
                }
            }
            self.talk.messages.push(Message::Assistant(reply.message));
            let length = reply.stop == Stop::Length;
            cut_off = if length { cut_off + 1 } else { 0 };

            if !reply.calls.is_empty() {
                let not_run = if length {
                    Some("Not run: your message was cut off at the output limit.")
                } else if shared.hub.stopping(&self.name) {
                    Some("Not run: the main agent stopped you.")
                } else {
                    None
                };
                let results = match not_run {
                    Some(why) => reply.calls.iter().map(|c| ToolResult {
                        id: c.id.clone(), error: true, image: None, text: why.into(),
                    }).collect(),
                    None => {
                        acted = true;
                        self.act(&reply.calls).await
                    }
                };
                for r in &results {
                    self.log(json!({"type": "tool_result", "id": r.id, "error": r.error, "text": r.text}))?;
                }
                self.push(Message::Tools(results))?;
                if cut_off < MAX_CUT_OFF {
                    continue;
                }
            } else if length && cut_off < MAX_CUT_OFF {
                self.push(Message::User("Your message was cut off at the output limit. Go on.".into()))?;
                continue;
            } else {
                self.save()?;
            }
            // A subagent's jobs always end, and then there is mail.
            if self.name != MAIN && shared.hub.has_jobs(&self.name) {
                shared.hub.wait(&self.name, FOREVER).await;
                continue;
            }
            return Ok(Ok(Turn { text: reply.text, acted }));
        }
    }

    /// Run tool calls. Each one gets exactly one result, as the providers demand. Mail ends the
    /// waiting: a command that isn't done goes on in the background, and its output comes later.
    async fn act(&self, calls: &[ToolCall]) -> Vec<ToolResult> {
        let shared = &self.shared;
        let (mut outcomes, mut images) = (BTreeMap::<usize, Outcome>::new(), BTreeMap::<usize, Image>::new());
        let (mut jobs, mut looks, mut waits) = (vec![], vec![], vec![]);
        for (i, call) in calls.iter().enumerate() {
            let outcome = match (&call.input, call.name.as_str()) {
                (None, _) => Err("The arguments are not valid JSON, so nothing was run.".to_string()),
                (Some(input), "bash") => match self.start_job(input) {
                    Ok((id, Some(receiver))) => {
                        jobs.push((i, id, receiver));
                        continue;
                    }
                    Ok((id, None)) => Ok(format!("Running in the background as job {id}. Its output will come as mail.")),
                    Err(why) => Err(why),
                },
                (Some(input), "view_image") if shared.images => match tools::string(input, "path") {
                    Ok(path) => {
                        looks.push(async move { (i, path, shared.container.image(path).await) });
                        continue;
                    }
                    Err(why) => Err(why),
                },
                (Some(input), "wait") => match tools::seconds(input, 600, tools::MAX_SECONDS) {
                    Ok(seconds) => {
                        waits.push((i, seconds));
                        continue;
                    }
                    Err(why) => Err(why),
                },
                (Some(input), "stop") => self.stop(input).await,
                (Some(input), "spawn_agent") if self.name == MAIN && shared.hub.limit > 0 => self.spawn(input),
                (Some(input), "send_message") if shared.hub.limit > 0 => (|| {
                    let (to, text) = (tools::string(input, "to")?, tools::string(input, "text")?);
                    shared.hub.message(&self.name, to, text).map(|()| "Sent.".into())
                })(),
                (_, name) => Err(format!("There is no tool {name:?}.")),
            };
            outcomes.insert(i, outcome);
        }
        for (i, path, result) in join_all(looks).await {
            outcomes.insert(i, match result {
                Ok(image) => {
                    images.insert(i, image);
                    Ok(format!("[image: {path}]"))
                }
                Err(e) => Err(format!("{e:#}")),
            });
        }

        let waited_for_jobs = !jobs.is_empty();
        let mut interrupted = pin!(async {
            shared.hub.wait(&self.name, FOREVER).await;
            if !shared.hub.stopping(&self.name) {
                tokio::time::sleep(GRACE).await;
            }
        });
        let mut interrupt = false;
        for (i, id, mut receiver) in jobs {
            if !interrupt {
                tokio::select! {
                    biased;
                    outcome = &mut receiver => {
                        outcomes.insert(i, outcome.unwrap_or(Err("This was stopped.".into())));
                        continue;
                    }
                    _ = &mut interrupted => interrupt = true,
                }
            }
            let outcome = if shared.hub.stopping(&self.name) {
                Err("The main agent stopped you, and this with you.".into())
            } else if shared.hub.detach(id) {
                Ok(format!("Mail came, so this now runs in the background, as job {id}. Its output will come as mail."))
            } else {
                receiver.await.unwrap_or(Err("This was stopped.".into())) // It is there already.
            };
            outcomes.insert(i, outcome);
        }
        // Commands in the same message were waited for already.
        if let Some(seconds) = waits.iter().map(|w| w.1).min() {
            let text = if waited_for_jobs {
                "The other calls ended.".into()
            } else if self.name == MAIN && !shared.hub.busy() {
                "Nothing is running, so no mail can come.".into()
            } else if shared.hub.wait(&self.name, Duration::from_secs(seconds)).await {
                "Mail came.".into()
            } else {
                format!("No mail came in {seconds} s. Still there:\n{}", shared.hub.overview(&self.name))
            };
            outcomes.extend(waits.iter().map(|w| (w.0, Ok(text.clone()))));
        }

        calls.iter().enumerate().map(|(i, call)| {
            let outcome = outcomes.remove(&i).unwrap_or(Err("This failed.".into()));
            ToolResult {
                id: call.id.clone(), error: outcome.is_err(), image: images.remove(&i), text: outcome.unwrap_or_else(|e| e),
            }
        }).collect()
    }

    /// The job's number, and where its output comes unless it is in the background.
    #[allow(clippy::type_complexity)]
    fn start_job(&self, input: &Value) -> Result<(u64, Option<tokio::sync::oneshot::Receiver<Outcome>>), String> {
        let command = tools::string(input, "command")?.to_string();
        let background = match &input["background"] {
            Value::Null => false,
            value => value.as_bool().ok_or("`background` has to be true or false.")?,
        };
        let seconds = if background {
            tools::seconds(input, 3600, tools::MAX_BACKGROUND_SECONDS)?
        } else {
            tools::seconds(input, 120, tools::MAX_SECONDS)?
        };
        let shared = self.shared.clone();
        let id = {
            let mut ledger = shared.ledger.lock().unwrap();
            ledger.jobs += 1;
            ledger.jobs
        };
        shared.save_ledger().map_err(|e| format!("{e:#}"))?;
        let receiver = shared.hub.start_job(id, &self.name, &command, background).ok_or("The main agent stopped you.")?;
        tokio::spawn(async move {
            let outcome = tools::bash(&shared.container, id, &command, seconds).await;
            shared.hub.finish_job(id, outcome);
        });
        Ok((id, (!background).then_some(receiver)))
    }

    async fn stop(&self, input: &Value) -> Outcome {
        let shared = &self.shared;
        let target = match &input["target"] {
            Value::Number(id) => id.to_string(),
            _ => tools::string(input, "target")?.to_string(),
        };
        if let Ok(id) = target.trim_start_matches("job ").parse::<u64>() {
            let receiver = shared.hub.attach(id, &self.name)?;
            shared.container.kill(&[id]).await.map_err(|e| format!("{e:#}"))?;
            let output = match tokio::time::timeout(Duration::from_secs(20), receiver).await {
                Ok(Ok(output)) => output.unwrap_or_else(|e| e),
                _ => return Err(format!("Job {id} was told to stop, but didn't end yet.")),
            };
            return Ok(format!("Stopped. Its output:\n{output}"));
        }
        if self.name != MAIN {
            return Err("Only the main agent can stop agents.".into());
        }
        shared.hub.stop(&target)?;
        Ok(format!("{target} and its jobs are stopped. send_message continues it."))
    }

    fn spawn(&self, input: &Value) -> Outcome {
        let shared = &self.shared;
        let (name, instructions) = (tools::string(input, "name")?, tools::string(input, "instructions")?);
        let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        // `stop` takes a number for a job.
        if !name.starts_with(|c: char| c.is_ascii_lowercase()) || name.len() > 32 || !name.chars().all(valid) {
            return Err("`name` has to be 1 to 32 lowercase letters, digits and hyphens, and start with a letter.".into());
        }
        shared.hub.join(name, true)?;
        shared.ledger.lock().unwrap().subagents.insert(name.into());
        let text = format!(
            "# Background: the main agent's task\n\nThis is what the main agent was asked. Its rules are yours too, but \
             do only your part, which is below.\n\n<task>\n{}\n</task>\n\nThere are {} left for all of it.\n\n# Your part\n\n\
             {instructions}", self.talk.instructions.join("\n\n"), shared.time_left());
        shared.launch(name, Conversation::default(), Some(text));
        shared.save_ledger().map_err(|e| format!("{e:#}"))?;
        Ok(format!("{name} is running."))
    }

    /// One answer, however many tries it takes. `None` if the conversation is too long.
    async fn ask(&mut self, extra: Option<Message>) -> Result<Result<Option<Reply>, End>> {
        let mut failures = 0;
        loop {
            if self.shared.hub.stopping(&self.name) {
                return Ok(Err(End::Stopped));
            }
            let spent = self.shared.ledger.lock().unwrap().spent_usd;
            if self.shared.budget_usd.is_some_and(|b| spent >= b) {
                return Ok(Err(End::Budget));
            }
            let messages: Vec<Message> = self.talk.messages.iter().cloned().chain(extra.clone()).collect();
            let (raw, result) = self.shared.provider
                .ask(&self.session, &self.system, &self.tools, &messages, self.shared.max_output).await;
            self.log(json!({"type": "answer", "answer": raw}))?;
            let failure = match result {
                Ok(reply) => {
                    self.count(reply.usage)?;
                    self.talk.tokens = reply.usage.input + reply.usage.output;
                    {
                        let models = &mut self.shared.report.lock().unwrap().models;
                        if !models.contains(&reply.model) {
                            models.push(reply.model.clone());
                        }
                    }
                    self.shared.send_report();
                    if let Stop::Refused(why) = reply.stop {
                        return Ok(Err(End::Refused(why)));
                    }
                    return Ok(Ok(Some(reply)));
                }
                Err(failure) => failure,
            };
            match failure {
                Failure::ContextFull => return Ok(Ok(None)),
                Failure::Refused(why) => return Ok(Err(End::Refused(why))),
                Failure::Fatal(why) => bail!("the model can't be used: {why}"),
                Failure::Retry { why, after, usage } => {
                    self.count(usage)?;
                    failures += 1;
                    self.shared.report.lock().unwrap().retries += 1;
                    self.shared.send_report();
                    if failures >= MAX_FAILURES {
                        bail!("{failures} failures in a row, the last one: {why}");
                    }
                    let wait = Duration::from_secs_f64((self.shared.retry_seconds * 2f64.powi(failures as i32 - 1)).min(600.0));
                    let wait = wait.max(after.unwrap_or_default().min(Duration::from_secs(3600)));
                    self.log(json!({"type": "retry", "why": why, "wait_seconds": wait.as_secs_f64()}))?;
                    self.shared.hub.wait_for_stop(&self.name, wait).await;
                }
            }
        }
    }

    /// Replace the conversation by the model's own summary of it. The same for every model, and
    /// started as a new conversation, because reasoning can't be moved into a changed one.
    async fn compact(&mut self) -> Result<Result<(), End>> {
        let mut notes = String::new();
        for _ in 0..3 {
            match self.ask(Some(Message::User(SUMMARIZE.into()))).await? {
                Ok(Some(reply)) => notes = reply.text,
                Ok(None) => {
                    // Still too long. Drop the oldest half, but start with a user's message.
                    let messages = &mut self.talk.messages;
                    let half = messages.len() / 2;
                    let Some(start) = (half..messages.len()).find(|&i| matches!(messages[i], Message::Assistant(_))) else {
                        bail!("the task doesn't fit in the model's context");
                    };
                    messages.drain(..start);
                    messages.insert(0, Message::User(self.talk.instructions.join("\n\n")));
                }
                Err(end) => return Ok(Err(end)),
            }
            if !notes.trim().is_empty() {
                break;
            }
        }
        if notes.trim().is_empty() {
            notes = "(You wrote none. Look at your files.)".into();
        }
        self.shared.report.lock().unwrap().compactions += 1;
        self.log(json!({"type": "compacted", "notes": notes}))?;
        let task = self.talk.instructions.join("\n\n");
        self.talk.messages.clear();
        self.talk.tokens = 0;
        let running = match self.shared.hub.overview(&self.name) {
            list if list.is_empty() => list,
            list => format!("\n\nRight now there are:\n{list}"),
        };
        self.push(Message::User(format!(
            "{task}\n\n# Your notes so far\n\nThe earlier conversation was removed to save space. You wrote this \
             about it:\n\n{notes}{running}\n\nContinue with the task.")))?;
        Ok(Ok(()))
    }

    /// When the submission's payload runs, by the grader that the agent has too. `None` if it fails.
    async fn grade(&mut self) -> Result<Option<f64>> {
        let files = self.shared.container.exec("find submission -type f -exec sha1sum {} + | sort", 120).await?.stdout;
        if let Some((graded, seconds)) = &self.graded && *graded == files {
            return Ok(*seconds);
        }
        let command = "test -e submission/solve && acekit grade /task submission 2> /dev/null";
        let output = self.shared.container.exec(command, 7200).await?.stdout;
        let seconds = serde_json::from_str::<Value>(&output).ok().and_then(|r| r["payload_seconds"].as_f64());
        self.graded = Some((files, seconds));
        Ok(seconds)
    }

    fn count(&self, usage: Usage) -> Result<()> {
        {
            let mut report = self.shared.report.lock().unwrap();
            report.usage.add(usage);
            if self.name != MAIN {
                report.subagents.entry(self.name.clone()).or_default().usage.add(usage);
            }
        }
        self.shared.ledger.lock().unwrap().spent_usd += usage.cost_usd.unwrap_or(0.0);
        self.shared.save_ledger()
    }

    fn push(&mut self, message: Message) -> Result<()> {
        match &message {
            Message::User(text) => self.log(json!({"type": "user", "text": text}))?,
            Message::Mail(text) => self.log(json!({"type": "mail", "text": text}))?,
            _ => {}
        }
        self.talk.messages.push(message);
        self.save()
    }

    fn save(&self) -> Result<()> {
        save(&self.shared.file(&self.name), &self.talk)
    }

    fn log(&self, event: Value) -> Result<()> {
        self.shared.log(&self.name, event)
    }
}
