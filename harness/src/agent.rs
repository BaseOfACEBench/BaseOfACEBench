//! The loop: ask the model, run its tool calls, and make it go on when it stops too early.

use std::{fs::File, io::Write, path::PathBuf, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};

use anyhow::{Result, bail};
use futures::future::join_all;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{
    container::{Container, send},
    model::{Failure, Message, Provider, Reply, Stop, Tool, ToolResult, Usage},
    tools,
};

const MAX_FAILURES: u32 = 8; // In a row. The waits add up to about 20 minutes.
const MAX_IDLE_STOPS: u32 = 3; // In a row, without using a tool in between.
const MAX_CUT_OFF: u32 = 3; // In a row.
const SYSTEM: &str = "Your tools act in the task's container, as described in the task. \
    Use them for everything, including reading and writing files.";
const SUMMARIZE: &str = "This conversation is getting too long and will be shortened. Don't use tools now. \
    Write down everything you need to go on with the task: what you found out, with exact addresses, values \
    and file paths, what you tried and why it failed, what is running, and what you planned next. Your next \
    messages will only have the task and this text.";

/// The conversation, saved so that the next stage can continue it.
#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub session: String,
    /// What the user asked, one for each stage.
    pub instructions: Vec<String>,
    pub messages: Vec<Message>,
    /// The size of the conversation in tokens, as of the last answer.
    pub tokens: u64,
    pub spent_usd: f64,
}

pub struct Agent {
    pub provider: Provider,
    pub container: Container,
    pub tools: Vec<Tool>,
    pub images: bool,
    pub max_output: u64,
    pub compact_at: u64,
    pub budget_usd: Option<f64>,
    pub time_limit: Duration,
    pub until_solved: bool,
    pub retry_seconds: f64,
    pub state: State,
    pub state_file: PathBuf,
    pub log: File,
    pub started: Instant,
    pub report: Report,
    pub graded: Option<(String, Option<f64>)>,
}

/// What this stage did and cost so far.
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
}

/// Why a stage ended. Everything else is an error.
enum End {
    Refused(String),
    Budget,
}

impl Agent {
    pub async fn run(&mut self, instruction: String) -> Result<()> {
        self.state.instructions.push(instruction.clone());
        self.push(Message::User(instruction))?;
        let ended = match self.work().await? {
            Ok(why) => why.to_string(),
            Err(End::Budget) => "budget spent".into(),
            Err(End::Refused(why)) => {
                self.report.refusal = Some(why);
                "refused".into()
            }
        };
        self.report.ended = Some(ended);
        self.save()?;
        self.send_report();
        Ok(())
    }

    async fn work(&mut self) -> Result<Result<&'static str, End>> {
        let (mut idle, mut acted, mut cut_off) = (0, false, 0);
        loop {
            if self.state.tokens > self.compact_at
                && let Err(end) = self.compact().await?
            {
                return Ok(Err(end));
            }
            let reply = match self.ask(None).await? {
                Ok(Some(reply)) => reply,
                Ok(None) => {
                    // Too long already. The newest outputs are the likely reason.
                    if let Some(Message::Tools(results)) = self.state.messages.last_mut() {
                        for result in results {
                            result.text = tools::shorten(&result.text, 2000);
                            result.image = None;
                        }
                    }
                    if let Err(end) = self.compact().await? {
                        return Ok(Err(end));
                    }
                    continue;
                }
                Err(end) => return Ok(Err(end)),
            };
            self.report.turns += 1;
            self.state.messages.push(Message::Assistant(reply.message));
            let length = reply.stop == Stop::Length;
            cut_off = if length { cut_off + 1 } else { 0 };

            if !reply.calls.is_empty() {
                let results = if length {
                    reply.calls.iter().map(|c| ToolResult {
                        id: c.id.clone(), error: true, image: None,
                        text: "Not run: your message was cut off at the output limit.".into(),
                    }).collect()
                } else {
                    acted = true;
                    join_all(reply.calls.iter().map(|c| tools::run(&self.container, c, self.images))).await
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
            }

            // The model thinks it is done, or gave up. Only a first solve ends a stage early.
            let payload_seconds = self.grade().await?;
            self.report.stops.push(json!({
                "seconds": self.started.elapsed().as_secs(), "cost_usd": self.report.usage.cost_usd,
                "turns": self.report.turns, "payload_seconds": payload_seconds}));
            self.send_report();
            idle = if acted { 0 } else { idle + 1 };
            (acted, cut_off) = (false, 0);
            if self.until_solved && payload_seconds.is_some() {
                return Ok(Ok("solved"));
            }
            if idle >= MAX_IDLE_STOPS {
                return Ok(Ok("stopped"));
            }
            let status = match payload_seconds {
                None => "There is no submission that passes `acekit grade`".into(),
                Some(s) => format!("Your submission passes, and its payload runs at {s:.3} s"),
            };
            let left = self.time_limit.saturating_sub(self.started.elapsed()).as_secs();
            self.push(Message::User(format!(
                "{status}. You have {} h {} min left. Keep working on the task.", left / 3600, left % 3600 / 60)))?;
        }
    }

    /// One answer, however many tries it takes. `None` if the conversation is too long.
    async fn ask(&mut self, extra: Option<Message>) -> Result<Result<Option<Reply>, End>> {
        let mut failures = 0;
        loop {
            if self.budget_usd.is_some_and(|b| self.state.spent_usd >= b) {
                return Ok(Err(End::Budget));
            }
            let messages: Vec<Message> = self.state.messages.iter().cloned().chain(extra.clone()).collect();
            let (raw, result) = self.provider.ask(SYSTEM, &self.tools, &messages, self.max_output).await;
            self.log(json!({"type": "answer", "answer": raw}))?;
            let failure = match result {
                Ok(reply) => {
                    self.count(reply.usage);
                    self.state.tokens = reply.usage.input + reply.usage.output;
                    if !self.report.models.contains(&reply.model) {
                        self.report.models.push(reply.model.clone());
                    }
                    self.send_report();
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
                    self.count(usage);
                    failures += 1;
                    self.report.retries += 1;
                    self.send_report();
                    if failures >= MAX_FAILURES {
                        bail!("{failures} failures in a row, the last one: {why}");
                    }
                    let wait = Duration::from_secs_f64((self.retry_seconds * 2f64.powi(failures as i32 - 1)).min(600.0));
                    let wait = wait.max(after.unwrap_or_default().min(Duration::from_secs(3600)));
                    self.log(json!({"type": "retry", "why": why, "wait_seconds": wait.as_secs_f64()}))?;
                    tokio::time::sleep(wait).await;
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
                    let messages = &mut self.state.messages;
                    let half = messages.len() / 2;
                    let Some(start) = (half..messages.len()).find(|&i| matches!(messages[i], Message::Assistant(_))) else {
                        bail!("the task doesn't fit in the model's context");
                    };
                    messages.drain(..start);
                    messages.insert(0, Message::User(self.state.instructions.join("\n\n")));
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
        self.report.compactions += 1;
        self.log(json!({"type": "compacted", "notes": notes}))?;
        let task = self.state.instructions.join("\n\n");
        self.state.messages.clear();
        self.state.tokens = 0;
        self.push(Message::User(format!(
            "{task}\n\n# Your notes so far\n\nThe earlier conversation was removed to save space. You wrote this \
             about it:\n\n{notes}\n\nContinue with the task.")))?;
        Ok(Ok(()))
    }

    /// When the submission's payload runs, by the grader that the agent has too. `None` if it fails.
    async fn grade(&mut self) -> Result<Option<f64>> {
        let files = self.container.exec("find submission -type f -exec sha1sum {} + | sort", 120).await?.stdout;
        if let Some((graded, seconds)) = &self.graded && *graded == files {
            return Ok(*seconds);
        }
        let command = "test -e submission/solve && acekit grade /task submission 2> /dev/null";
        let output = self.container.exec(command, 7200).await?.stdout;
        let seconds = serde_json::from_str::<Value>(&output).ok().and_then(|r| r["payload_seconds"].as_f64());
        self.graded = Some((files, seconds));
        Ok(seconds)
    }

    fn count(&mut self, usage: Usage) {
        let total = &mut self.report.usage;
        total.input += usage.input;
        total.cache_read += usage.cache_read;
        total.cache_write += usage.cache_write;
        total.output += usage.output;
        if let Some(cost) = usage.cost_usd {
            total.cost_usd = Some(total.cost_usd.unwrap_or(0.0) + cost);
            self.state.spent_usd += cost;
        }
    }

    fn push(&mut self, message: Message) -> Result<()> {
        if let Message::User(text) = &message {
            self.log(json!({"type": "user", "text": text}))?;
        }
        self.state.messages.push(message);
        self.save()
    }

    fn save(&self) -> Result<()> {
        let new = self.state_file.with_extension("new");
        std::fs::write(&new, serde_json::to_vec(&self.state)?)?;
        Ok(std::fs::rename(new, &self.state_file)?)
    }

    fn log(&mut self, mut event: Value) -> Result<()> {
        event["time"] = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64().into();
        Ok(writeln!(self.log, "{event}")?)
    }

    /// Everything that can change a score, for the log and the report.
    pub fn settings(&mut self, settings: Value) -> Result<()> {
        self.report.settings = settings.clone();
        self.log(json!({"type": "settings", "settings": settings}))
    }

    fn send_report(&self) {
        send(&json!({"report": self.report}));
    }
}
