//! The loop: ask the model, run its tool calls, and make it go on when it stops too early.
//!
//! The main agent and each subagent run this at the same time, and share what is in `Shared`.

use std::{
    collections::BTreeMap, fs::File, future::Future, io::Write, path::{Path, PathBuf}, pin::{Pin, pin},
    sync::{Arc, Mutex, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use futures::future::join_all;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};

use crate::{
    container::{Container, send},
    hub::{FOREVER, Hub, MAIN, Outcome},
    model::{Failure, Image, Message, Provider, Reply, Stop, Tool, ToolCall, ToolResult, Usage},
    tools,
};

const MAX_FAILURES: u32 = 8; // In a row, not counting those of an outage.
const MAX_IDLE_STOPS: u32 = 3; // In a row, without using a tool in between.
const MAX_CUT_OFF: u32 = 3; // In a row.
/// When mail comes, commands get this long to end before they go to the background.
const GRACE: Duration = Duration::from_secs(1);
/// How long the main agent may do nothing while others work, before it hears how things are.
const MAX_QUIET: Duration = Duration::from_secs(600);
const SYSTEM: &str = "Your tools act in the task's container, as described in the task. \
    Use them for everything, including reading and writing files.";
/// Room for `SUMMARIZE` and for errors in our estimates.
const SPARE_TOKENS: u64 = 1000;
/// The least that the notes about a conversation may have.
const MIN_NOTES: u64 = 2000;
const MAX_GRADING_SECONDS: u64 = 7200;
const COST_LIMIT: &str = "You have spent the money you were given. This is your last message, so don't use tools. \
    Write down what you found, how sure you are, what is left to do, and where your files are.";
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
    /// The size of the conversation in tokens, as of the last answer. 0 if it isn't known.
    tokens: u64,
}

/// What else the next stage needs. The conversations are in files next to this one.
#[derive(Default, Serialize, Deserialize)]
pub struct Ledger {
    pub session: String,
    pub spent_usd: f64,
    /// The number of the last job.
    pub jobs: u64,
    pub subagents: BTreeMap<String, Account>,
}

/// What a subagent spent in all stages, and may spend.
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Account {
    spent_usd: f64,
    max_usd: Option<f64>,
}

impl Account {
    fn is_empty(&self) -> bool {
        self.max_usd.is_some_and(|max| self.spent_usd >= max)
    }
}

pub struct Shared {
    pub provider: Provider,
    pub container: Container,
    pub hub: Hub,
    /// Until the model turns out not to take any.
    pub images: AtomicBool,
    pub context: u64,
    pub max_output: u64,
    pub compact_at: u64,
    pub budget_usd: Option<f64>,
    /// Bedrock has no costs without prices, and not all can be looked up.
    pub costs_known: bool,
    pub time_limit: Duration,
    pub until_solved: bool,
    pub retry_seconds: f64,
    /// How long the provider may be down.
    pub outage: Duration,
    pub started: Instant,
    pub state_file: PathBuf,
    pub session: String,
    pub ledger: Mutex<Ledger>,
    pub log: Mutex<File>,
    pub report: Mutex<Report>,
    /// The job that grades a submission now.
    pub grading: Mutex<Option<u64>>,
    /// The copy that passed, if that ends the stage.
    pub solved: Mutex<Option<String>>,
}

pub struct Agent {
    shared: Arc<Shared>,
    name: String,
    /// For the provider's cache.
    session: String,
    system: String,
    tools: Vec<Tool>,
    talk: Conversation,
}

/// What this stage did and cost so far. The totals include the subagents.
#[derive(Default, Serialize)]
pub struct Report {
    pub settings: Value,
    pub usage: Usage,
    pub turns: u32,
    /// When the main agent ended its turn with nothing running.
    pub stops: Vec<Value>,
    /// Its uses of `submit`, with the result.
    pub submits: Vec<Value>,
    pub retries: u32,
    /// How long the main agent waited to try again. The time limit goes on meanwhile.
    pub waited_seconds: f64,
    pub compactions: u32,
    /// Whether the model turned out not to take images, so that `view_image` was removed.
    pub images_rejected: bool,
    pub models: Vec<String>,
    pub ended: Option<String>,
    /// The one that ended the main agent's work.
    pub refusal: Option<String>,
    /// All of them, by any agent, also those that a second try got past.
    pub refusals: Vec<Refusal>,
    pub subagents: BTreeMap<String, SubagentReport>,
}

#[derive(Serialize)]
pub struct Refusal {
    agent: String,
    why: String,
    seconds: u64,
    /// Whether the same request was answered on the second try.
    recovered: bool,
}

#[derive(Default, Serialize)]
pub struct SubagentReport {
    pub usage: Usage,
    pub turns: u32,
    /// How often it ended its work, for any reason.
    pub ends: u32,
    pub waited_seconds: f64,
    pub refusal: Option<String>,
}

/// Why an agent ended. Everything else is an error.
enum End {
    Refused(String),
    Budget,
    /// The main agent stopped this subagent, or the main agent's submission passed.
    Stopped,
    /// This subagent reached its own limit. It has the text that it wrote then.
    CostLimit(String),
}

/// A job's number, and where its output comes unless it is in the background.
type Started = (u64, Option<tokio::sync::oneshot::Receiver<Outcome>>);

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

    fn moment(&self, report: &Report) -> Value {
        json!({"seconds": self.started.elapsed().as_secs(), "cost_usd": report.usage.cost_usd, "turns": report.turns})
    }

    /// The number for a new job.
    fn next_job(&self) -> Result<u64, String> {
        let id = {
            let mut ledger = self.ledger.lock().unwrap();
            ledger.jobs += 1;
            ledger.jobs
        };
        self.save_ledger().map_err(|e| format!("{e:#}"))?;
        Ok(id)
    }

    fn time_left(&self) -> String {
        let left = self.time_limit.saturating_sub(self.started.elapsed()).as_secs();
        format!("{} h {} min", left / 3600, left % 3600 / 60)
    }

    /// What a subagent spent, in words. Empty if we don't know.
    fn cost(&self, account: &Account) -> String {
        match account.max_usd {
            _ if !self.costs_known => String::new(),
            Some(max) => format!("${:.2} of its ${max:.2} spent", account.spent_usd),
            None => format!("${:.2} spent", account.spent_usd),
        }
    }

    fn overview(&self, name: &str) -> String {
        let accounts = self.ledger.lock().unwrap().subagents.clone();
        let costs = accounts.iter().map(|(name, a)| (name.clone(), self.cost(a))).filter(|(_, cost)| !cost.is_empty()).collect();
        self.hub.overview(name, &costs)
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
                subagents, so don't change or stop what isn't yours. Your commands start in your own folder, \
                `~/research/{name}`. Keep your files there. You can read the others' files, but copy one before you \
                change it. Only the main agent changes `~/submission`, unless it asks you to. When you end your turn, your last \
                message goes to the main agent, which sees nothing else of your work. So put in it what you found, \
                how sure you are, and where your files are.")
        };
        let tools = tools::list(shared.images.load(Ordering::Relaxed), shared.hub.limit > 0, main);
        Self { shared, name: name.into(), session, system, tools, talk }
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
            for name in names.keys() {
                if let Some(talk) = load(&shared.file(name))? && shared.hub.join(name, false).is_ok() {
                    shared.launch(name, talk, None);
                }
            }
            if !names.is_empty() {
                text += &format!("\n\nAll background jobs and subagents were stopped before this stage. \
                    You can continue the subagents with send_message: {}.", Vec::from_iter(names.into_keys()).join(", "));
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
            Err(End::Stopped | End::CostLimit(_)) => bail!("only subagents end like this"),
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

    /// The main agent's work. It goes on until a first solve is submitted, or it does nothing any more.
    async fn lead(&mut self) -> Result<Result<&'static str, End>> {
        let shared = self.shared.clone();
        let (mut idle, mut acted) = (0, false);
        loop {
            match self.work().await? {
                Ok(turn) => acted |= turn.acted,
                Err(End::Stopped) => {
                    let Some(copy) = shared.solved.lock().unwrap().take() else { bail!("the main agent was stopped") };
                    shared.stop_all().await?;
                    // What passed is the result, also if somebody changed the submission meanwhile.
                    let command = format!("diff -r submission {copy} || {{ mkdir -p research; \
                        mv submission research/submission-after-submit-$(date +%s); cp -a {copy} submission; }}");
                    let output = shared.container.exec(&command, 120).await?;
                    if output.code != 0 {
                        bail!("putting the submission back: {}", output.stderr);
                    }
                    return Ok(Ok("solved"));
                }
                Err(end) => return Ok(Err(end)),
            }
            // The model waits for others, or gave up. It uses `submit` when it is done.
            if shared.hub.busy() {
                if !shared.hub.wait(MAIN, MAX_QUIET).await {
                    self.push(Message::User(format!("No mail came for a while. You have {} left. Still there:\n{}",
                        shared.time_left(), shared.overview(MAIN))))?;
                }
                continue;
            }
            {
                let mut report = shared.report.lock().unwrap();
                let stop = shared.moment(&report);
                report.stops.push(stop);
            }
            shared.send_report();
            idle = if acted { 0 } else { idle + 1 };
            acted = false;
            if idle >= MAX_IDLE_STOPS {
                return Ok(Ok("stopped"));
            }
            self.push(Message::User(format!(
                "You have {} left. Keep working on the task. Nobody will answer questions, so decide yourself. \
                    Use `submit` when you have a submission that passes.",
                shared.time_left())))?;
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
            let account = shared.ledger.lock().unwrap().subagents.get(name).copied().unwrap_or_default();
            let cost = match shared.cost(&account) {
                cost if cost.is_empty() => cost,
                cost => format!(", {cost}"),
            };
            let news = match result {
                Ok(Ok(turn)) => Some(format!("[Agent {name} is done{cost}]\n{}", tools::shorten(&turn.text, tools::MAX_OUTPUT))),
                Ok(Err(End::CostLimit(text))) => Some(format!(
                    "[Agent {name} reached its cost limit{cost}. send_message with add_cost_usd continues it]\n{}",
                    tools::shorten(&text, tools::MAX_OUTPUT))),
                Ok(Err(End::Stopped)) => None,
                Ok(Err(End::Budget)) => Some(format!("[Agent {name} ended: the budget is spent]")),
                Ok(Err(End::Refused(why))) => {
                    refusal = Some(why.clone());
                    Some(format!("[System: agent {name} could not finish{cost}. A safety filter or the model itself refused \
                        its last request twice. That can be a false positive, and says nothing about whether its \
                        approach works. Its files are in `~/research/{name}`. If its part still matters, start a new \
                        agent with a new name. Say plainly and accurately in its instructions what the work is and \
                        what it is for, and give it what is known so far. A message to {name} continues the same \
                        conversation, which will probably be refused again.]\nThe reason given: {why}"))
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
            if self.out_of_money() {
                self.push(Message::User(COST_LIMIT.into()))?;
                let mut text = "(It wrote nothing at its end.)".to_string();
                match self.ask(None, shared.max_output).await? {
                    Ok(Some(reply)) => {
                        let results: Vec<ToolResult> = reply.calls.iter().map(|c| ToolResult {
                            id: c.id.clone(), error: true, image: None, text: "Not run: your money is spent.".into(),
                        }).collect();
                        self.talk.messages.push(Message::Assistant(reply.message));
                        if !results.is_empty() {
                            self.talk.messages.push(Message::Tools(results));
                        }
                        self.save()?;
                        if !reply.text.trim().is_empty() {
                            text = reply.text;
                        }
                    }
                    Ok(None) => {} // Too long. It is shortened if the agent continues.
                    Err(end) => return Ok(Err(end)),
                }
                return Ok(Err(End::CostLimit(text)));
            }
            if self.size() > shared.compact_at {
                // The request for notes has to fit too, with its answer.
                if self.size() + SPARE_TOKENS + shared.max_output > shared.context {
                    self.shorten_newest();
                }
                if let Err(end) = self.compact().await? {
                    return Ok(Err(end));
                }
            }
            let reply = match self.ask(None, shared.max_output).await? {
                Ok(Some(reply)) => reply,
                Ok(None) => {
                    // Too long already, so our estimate was wrong.
                    self.shorten_newest();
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
                    Some("Not run: you were stopped.")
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
                if !shared.hub.wait(&self.name, MAX_QUIET).await {
                    self.push(Message::User(format!("No mail came for a while. Your turn ends when these are done, so stop \
                        what you don't need:\n{}", shared.overview(&self.name))))?;
                }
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
                (Some(input), name) if let Some(why) = self.tools.iter().find(|t| t.name == name)
                    .and_then(|t| tools::unknown_arguments(t, input)) => Err(why),
                (Some(input), name) if name == "bash" || name == "submit" && self.name == MAIN => match
                    if name == "bash" { self.start_job(input) } else { self.submit(input).await }
                {
                    Ok((id, Some(receiver))) => {
                        // How long to wait. Grading takes as long as it takes.
                        let seconds = tools::seconds(input, 120, tools::MAX_SECONDS).ok().filter(|_| name == "bash");
                        jobs.push((i, id, receiver, seconds));
                        continue;
                    }
                    Ok((id, None)) => {
                        let file = if name == "bash" { self.output_so_far(id) } else { String::new() };
                        Ok(format!("Running in the background as job {id}. Its output will come as mail.{file}"))
                    }
                    Err(why) => Err(why),
                },
                (Some(input), "view_image") if shared.images.load(Ordering::Relaxed) => match tools::string(input, "path") {
                    Ok(path) => {
                        let folder = self.folder();
                        looks.push(async move { (i, path, shared.container.image(path, &folder).await) });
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
                (Some(input), "send_message") if shared.hub.limit > 0 => self.send_message(input),
                (Some(_), "status") if self.name == MAIN && shared.hub.limit > 0 => Ok(self.status()),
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
            shared.hub.wait_for_interrupt(&self.name).await;
            if !shared.hub.stopping(&self.name) {
                tokio::time::sleep(GRACE).await;
            }
        });
        let mut interrupt = false;
        let started = tokio::time::Instant::now();
        for (i, id, mut receiver, seconds) in jobs {
            let end = started + seconds.map_or(FOREVER, Duration::from_secs);
            let mut too_long = false;
            if !interrupt {
                tokio::select! {
                    biased;
                    outcome = &mut receiver => {
                        outcomes.insert(i, outcome.unwrap_or(Err("This was stopped.".into())));
                        continue;
                    }
                    _ = &mut interrupted => interrupt = true,
                    _ = tokio::time::sleep_until(end) => too_long = true,
                }
            }
            let outcome = if shared.hub.stopping(&self.name) {
                Err("You were stopped, and this with you.".into())
            } else if shared.hub.detach(id) {
                let (why, last) = if too_long {
                    let command = format!("tail -c 2000 {}", shared.container.output_file(id));
                    let last = shared.container.exec(&command, 30).await.map(|o| o.stdout).unwrap_or_default();
                    (format!("This isn't done after {} s", seconds.unwrap_or_default()), match last.trim() {
                        "" => " It wrote nothing so far.".into(),
                        last => format!(" The end of it:\n{last}"),
                    })
                } else {
                    ("Mail came".into(), String::new())
                };
                let file = if seconds.is_some() { self.output_so_far(id) } else { String::new() };
                Ok(format!("{why}, so this now runs in the background, as job {id}. Its output will come as mail.{file}{last}"))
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
                format!("No mail came in {seconds} s. Still there:\n{}", shared.overview(&self.name))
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

    /// Grade a copy of the submission. A pass ends the stage if it is the first one.
    async fn submit(&self, input: &Value) -> Result<Started, String> {
        let background = tools::flag(input, "background", false)?;
        let shared = self.shared.clone();
        if let Some(id) = *shared.grading.lock().unwrap() {
            return Err(format!("Job {id} is still grading your last submission. Wait for it, or stop it."));
        }
        let id = shared.next_job()?;
        let copy = format!("{}/submission-{id}", shared.container.folder);
        let command = format!("mkdir -p {} && test -e submission/solve && cp -a submission {copy}", shared.container.folder);
        if shared.container.exec(&command, 120).await.map_err(|e| format!("{e:#}"))?.code != 0 {
            return Err("There is no `~/submission/solve`, or it can't be copied.".into());
        }
        let receiver = shared.hub.start_job(id, MAIN, "submit", background).ok_or("You were stopped.")?;
        *shared.grading.lock().unwrap() = Some(id);
        tokio::spawn(async move {
            // Whoever runs the commands may join both outputs, so the errors go to a file.
            let command = format!("acekit grade /task {copy} 2> {copy}.log");
            let output = shared.container.exec_job(id, ".", &command, MAX_GRADING_SECONDS).await;
            let (text, seconds, finished) = match output {
                Ok(output) => {
                    let report = serde_json::from_str::<Value>(&output.stdout).unwrap_or_default();
                    // It has `payload_seconds` only if everything passed.
                    let mut text = output.stdout;
                    if report["payload_seconds"].is_null() {
                        let errors = shared.container.exec(&format!("tail -c 5000 {copy}.log"), 60).await;
                        text += &errors.map(|e| format!("\n{}", e.stdout)).unwrap_or_default();
                    }
                    (tools::shorten(&text, tools::MAX_OUTPUT), report["payload_seconds"].as_f64(), !report.is_null())
                }
                Err(e) => (format!("{e:#}"), None, false),
            };
            {
                let mut report = shared.report.lock().unwrap();
                let mut submit = shared.moment(&report);
                submit["finished"] = finished.into();
                submit["payload_seconds"] = seconds.into();
                report.submits.push(submit);
            }
            shared.send_report();
            *shared.grading.lock().unwrap() = None;
            if seconds.is_some() && shared.until_solved {
                *shared.solved.lock().unwrap() = Some(copy);
                shared.hub.stop_main();
            } else {
                let _ = shared.container.exec(&format!("rm -rf {copy} {copy}.log"), 60).await;
            }
            let verdict = match seconds {
                _ if !finished => "The grading didn't finish.".into(),
                Some(s) => format!("Your submission passes, and its payload runs at {s:.3} s."),
                None => "Your submission doesn't pass.".into(),
            };
            shared.hub.finish_job(id, Ok(format!("{verdict} The report:\n{text}")));
        });
        Ok((id, (!background).then_some(receiver)))
    }

    fn output_so_far(&self, id: u64) -> String {
        format!(" Its output so far is in {}.", self.shared.container.output_file(id))
    }

    /// Where its commands start, from the home directory. The research folder is saved with the results.
    fn folder(&self) -> String {
        if self.name == MAIN { ".".into() } else { format!("research/{}", self.name) }
    }

    /// Take the images out of the conversation, and `view_image` away. False if there were none.
    fn remove_images(&mut self) -> bool {
        let mut any = false;
        for message in &mut self.talk.messages {
            let Message::Tools(results) = message else { continue };
            for result in results.iter_mut().filter(|r| r.image.is_some()) {
                result.image = None;
                result.error = true;
                result.text = "You can't see images: the model doesn't take them.".into();
                any = true;
            }
        }
        self.tools.retain(|t| t.name != "view_image");
        any
    }

    fn start_job(&self, input: &Value) -> Result<Started, String> {
        let command = tools::string(input, "command")?.to_string();
        let background = tools::flag(input, "background", false)?;
        let seconds = if background {
            tools::seconds(input, 3600, tools::MAX_BACKGROUND_SECONDS)?
        } else {
            tools::seconds(input, 120, tools::MAX_SECONDS)? + tools::MORE_SECONDS
        };
        let shared = self.shared.clone();
        let id = shared.next_job()?;
        let receiver = shared.hub.start_job(id, &self.name, &command, background).ok_or("You were stopped.")?;
        let folder = self.folder();
        tokio::spawn(async move {
            let outcome = tools::bash(&shared.container, id, &folder, &command, seconds, background).await;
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

    fn status(&self) -> String {
        let shared = &self.shared;
        let mut lines = vec![format!("{} left.", shared.time_left())];
        if shared.costs_known {
            let spent = shared.ledger.lock().unwrap().spent_usd;
            let budget = shared.budget_usd.map(|b| format!(" of ${b:.2}")).unwrap_or_default();
            lines.push(format!("${spent:.2}{budget} spent by all agents together, you included."));
        }
        lines.push(match shared.overview(MAIN) {
            list if list.is_empty() => "No subagents and no background jobs.".into(),
            list => list,
        });
        lines.join("\n")
    }

    fn send_message(&self, input: &Value) -> Outcome {
        let shared = &self.shared;
        let (to, text) = (tools::string(input, "to")?, tools::string(input, "text")?);
        let interrupts = tools::flag(input, "interrupt", true)?;
        let more = if self.name == MAIN { tools::dollars(input, "add_cost_usd")? } else { None };
        // Before the message, because that wakes the agent.
        let raise = |by: f64| {
            if let Some(max) = shared.ledger.lock().unwrap().subagents.get_mut(to).and_then(|a| a.max_usd.as_mut()) {
                *max += by;
            }
        };
        raise(more.unwrap_or(0.0));
        let account = shared.ledger.lock().unwrap().subagents.get(to).copied().unwrap_or_default();
        let sent = if account.is_empty() {
            Err(format!("{to} has spent its money ({}). Only the main agent can give it more, with add_cost_usd.",
                shared.cost(&account)))
        } else {
            shared.hub.message(&self.name, to, text, interrupts)
        };
        if let Err(why) = sent {
            raise(-more.unwrap_or(0.0));
            return Err(why);
        }
        shared.save_ledger().map_err(|e| format!("{e:#}"))?;
        Ok("Sent.".into())
    }

    fn out_of_money(&self) -> bool {
        self.shared.ledger.lock().unwrap().subagents.get(&self.name).is_some_and(Account::is_empty)
    }

    fn spawn(&self, input: &Value) -> Outcome {
        let shared = &self.shared;
        let (name, instructions) = (tools::string(input, "name")?, tools::string(input, "instructions")?);
        let valid = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        // `stop` takes a number for a job.
        if !name.starts_with(|c: char| c.is_ascii_lowercase()) || name.len() > 32 || !name.chars().all(valid) {
            return Err("`name` has to be 1 to 32 lowercase letters, digits and hyphens, and start with a letter.".into());
        }
        let max_usd = tools::dollars(input, "max_cost_usd")?;
        if max_usd.is_some() && !shared.costs_known {
            return Err("The costs aren't known here, so max_cost_usd can't be used.".into());
        }
        shared.hub.join(name, true)?;
        shared.ledger.lock().unwrap().subagents.insert(name.into(), Account { spent_usd: 0.0, max_usd });
        let text = format!(
            "# Background: the main agent's task\n\nThis is what the main agent was asked. Its rules are yours too, but \
             do only your part, which is below.\n\n<task>\n{}\n</task>\n\nThere are {} left for all of it.\n\n# Your part\n\n\
             {instructions}", self.talk.instructions.join("\n\n"), shared.time_left());
        shared.launch(name, Conversation::default(), Some(text));
        shared.save_ledger().map_err(|e| format!("{e:#}"))?;
        Ok(format!("{name} is running."))
    }

    /// The conversation's size in tokens. What came after the last answer is estimated.
    fn size(&self) -> u64 {
        let (messages, known) = (&self.talk.messages, self.talk.tokens);
        let new = messages.iter().rev().take_while(|m| known == 0 || !matches!(m, Message::Assistant(_)));
        known + new.map(Message::tokens).sum::<u64>()
    }

    /// Cut what came after the last answer. The commands can be run again.
    fn shorten_newest(&mut self) {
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
    }

    /// One answer, however many tries it takes. `None` if the conversation is too long.
    /// A refused request is sent once more, because filters and models don't always decide the same.
    async fn ask(&mut self, extra: Option<Message>, max_output: u64) -> Result<Result<Option<Reply>, End>> {
        let (mut failures, mut bad, mut since) = (0, 0, None);
        let mut refused: Option<usize> = None; // Its place in the report.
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
                .ask(&self.session, &self.system, &self.tools, &messages, max_output).await;
            self.log(json!({"type": "answer", "answer": raw}))?;
            let failure = match result {
                Ok(reply) => {
                    self.count(reply.usage)?;
                    {
                        let models = &mut self.shared.report.lock().unwrap().models;
                        if !models.contains(&reply.model) {
                            models.push(reply.model.clone());
                        }
                    }
                    self.shared.send_report();
                    if let Stop::Refused(why) = reply.stop {
                        Failure::Refused(why)
                    } else {
                        self.talk.tokens = reply.usage.input + reply.usage.output;
                        if let Some(i) = refused {
                            self.shared.report.lock().unwrap().refusals[i].recovered = true;
                            self.shared.send_report();
                        }
                        return Ok(Ok(Some(reply)));
                    }
                }
                Err(failure) => failure,
            };
            match failure {
                Failure::ContextFull => return Ok(Ok(None)),
                Failure::NoImages(why) => {
                    if !self.remove_images() {
                        bail!("the model can't be used: {why}");
                    }
                    self.shared.images.store(false, Ordering::Relaxed);
                    self.shared.report.lock().unwrap().images_rejected = true;
                    self.log(json!({"type": "no_images", "why": why}))?;
                    self.save()?;
                }
                Failure::Refused(why) => {
                    self.log(json!({"type": "refused", "why": why, "again": refused.is_none()}))?;
                    let place = {
                        let refusals = &mut self.shared.report.lock().unwrap().refusals;
                        refusals.push(Refusal {
                            agent: self.name.clone(), why: why.clone(), recovered: false,
                            seconds: self.shared.started.elapsed().as_secs(),
                        });
                        refusals.len() - 1
                    };
                    self.shared.send_report();
                    if refused.replace(place).is_some() {
                        return Ok(Err(End::Refused(why)));
                    }
                }
                Failure::Fatal(why) => bail!("the model can't be used: {why}"),
                Failure::Retry { why, after, usage, outage } => {
                    self.count(usage)?;
                    failures += 1;
                    let down = since.get_or_insert_with(Instant::now).elapsed();
                    if !outage {
                        bad += 1;
                    }
                    self.shared.report.lock().unwrap().retries += 1;
                    if bad >= MAX_FAILURES || down >= self.shared.outage {
                        self.shared.send_report();
                        bail!("{failures} failures in a row, for {} s, the last one: {why}", down.as_secs());
                    }
                    let wait = Duration::from_secs_f64((self.shared.retry_seconds * 2f64.powi(failures - 1)).min(600.0));
                    let wait = wait.max(after.unwrap_or_default().min(Duration::from_secs(3600)));
                    let wait = wait.min(self.shared.outage - down); // Then try one last time.
                    {
                        // Before the waiting, because the time limit can end it.
                        let mut report = self.shared.report.lock().unwrap();
                        if self.name == MAIN {
                            report.waited_seconds += wait.as_secs_f64();
                        } else {
                            report.subagents.entry(self.name.clone()).or_default().waited_seconds += wait.as_secs_f64();
                        }
                    }
                    self.shared.send_report();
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
            let left = self.shared.context.saturating_sub(self.size() + SPARE_TOKENS);
            let max_output = left.max(MIN_NOTES).min(self.shared.max_output);
            match self.ask(Some(Message::User(SUMMARIZE.into())), max_output).await? {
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
                    self.talk.tokens = 0;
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
        let running = match self.shared.overview(&self.name) {
            list if list.is_empty() => list,
            list => format!("\n\nRight now there are:\n{list}"),
        };
        self.push(Message::User(format!(
            "{task}\n\n# Your notes so far\n\nThe earlier conversation was removed to save space. You wrote this \
             about it:\n\n{notes}{running}\n\nContinue with the task.")))?;
        Ok(Ok(()))
    }

    fn count(&self, usage: Usage) -> Result<()> {
        {
            let mut report = self.shared.report.lock().unwrap();
            report.usage.add(usage);
            if self.name != MAIN {
                report.subagents.entry(self.name.clone()).or_default().usage.add(usage);
            }
        }
        {
            let (mut ledger, cost) = (self.shared.ledger.lock().unwrap(), usage.cost_usd.unwrap_or(0.0));
            ledger.spent_usd += cost;
            if let Some(account) = ledger.subagents.get_mut(&self.name) {
                account.spent_usd += cost;
            }
        }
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
