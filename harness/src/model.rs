//! What the loop needs from a model, whichever provider serves it.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{bedrock::Bedrock, openrouter::OpenRouter};

#[derive(Clone, Serialize, Deserialize)]
pub enum Message {
    User(String),
    /// From other agents and jobs. To the provider, it comes from the user.
    Mail(String),
    /// The provider's own message, sent back unchanged. It holds the model's reasoning, which
    /// providers sign or encrypt, so nothing in it may be edited.
    Assistant(Value),
    Tools(Vec<ToolResult>),
}

impl Message {
    /// Roughly how many tokens it has. Rather too many than too few: hex dumps have about 3 bytes each.
    pub fn tokens(&self) -> u64 {
        const IMAGE: u64 = 2000;
        match self {
            Message::User(text) | Message::Mail(text) => text.len() as u64 / 3,
            Message::Assistant(message) => message.to_string().len() as u64 / 3,
            Message::Tools(results) => {
                results.iter().map(|r| r.text.len() as u64 / 3 + r.image.as_ref().map_or(0, |_| IMAGE)).sum()
            }
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ToolResult {
    pub id: String,
    pub text: String,
    pub error: bool,
    pub image: Option<Image>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Image {
    /// `png` or `jpeg`.
    pub format: String,
    pub base64: String,
}

pub struct Tool {
    pub name: &'static str,
    pub description: String,
    pub parameters: Value,
}

pub struct ToolCall {
    pub id: String,
    pub name: String,
    /// `None` if the model wrote invalid JSON.
    pub input: Option<Value>,
}

#[derive(Debug, PartialEq)]
pub enum Stop {
    /// The model ended its turn, with or without tool calls.
    Done,
    /// Cut off at the output limit, so its tool calls may be incomplete.
    Length,
    Refused(String),
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Usage {
    /// All input tokens, including cached ones.
    pub input: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub output: u64,
    pub cost_usd: Option<f64>,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.input += other.input;
        self.cache_read += other.cache_read;
        self.cache_write += other.cache_write;
        self.output += other.output;
        if let Some(cost) = other.cost_usd {
            self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + cost);
        }
    }
}

pub struct Reply {
    pub message: Value,
    pub text: String,
    pub calls: Vec<ToolCall>,
    pub stop: Stop,
    pub usage: Usage,
    /// The model that answered, as the provider names it.
    pub model: String,
}

pub enum Failure {
    /// Worth trying again. A failed answer can still cost money. In an `outage`, the provider is
    /// down, busy or out of reach, which can take long to pass.
    Retry { why: String, after: Option<Duration>, usage: Usage, outage: bool },
    /// The conversation doesn't fit in the model's context.
    ContextFull,
    /// The model takes no images, and there may be some in the conversation.
    NoImages(String),
    Refused(String),
    Fatal(String),
}

impl Failure {
    pub fn retry(why: impl Into<String>) -> Self {
        Failure::Retry { why: why.into(), after: None, usage: Usage::default(), outage: false }
    }

    /// The request or its answer was lost on the way.
    fn lost(error: reqwest::Error) -> Self {
        let why = format!("{:#}", anyhow::Error::from(error));
        Failure::Retry { why, after: None, usage: Usage::default(), outage: true }
    }

    /// An HTTP error, which both providers report with the usual status codes.
    pub fn from_status(status: u16, message: &str, after: Option<Duration>) -> Self {
        let lower = message.to_lowercase();
        let full = ["context length", "context window", "context_length", "too long", "too many tokens"];
        match status {
            400 | 413 if full.iter().any(|f| lower.contains(f)) => Failure::ContextFull,
            400 | 404 | 422 if ["support image", "support the image"].iter().any(|f| lower.contains(f)) => {
                Failure::NoImages(format!("{status}: {message}"))
            }
            408 | 409 | 424 | 429 | 500..=599 => {
                Failure::Retry { why: format!("{status}: {message}"), after, usage: Usage::default(), outage: true }
            }
            _ => Failure::Fatal(format!("{status}: {message}")),
        }
    }
}

/// What limits a model, where the provider tells us.
#[derive(Default)]
pub struct Limits {
    pub context: Option<u64>,
    pub output: Option<u64>,
    pub images: Option<bool>,
    /// Who serves the model, with the precision of its numbers if the provider knows it.
    pub hosts: Option<Value>,
}

pub enum Provider {
    OpenRouter(OpenRouter),
    Bedrock(Bedrock),
}

impl Provider {
    pub async fn limits(&self) -> anyhow::Result<Limits> {
        match self {
            Provider::OpenRouter(p) => p.limits().await,
            Provider::Bedrock(_) => Ok(Limits::default()),
        }
    }

    /// One request, without retries. Also returns the raw answer, for the log.
    pub async fn ask(
        &self, session: &str, system: &str, tools: &[Tool], messages: &[Message], max_output: u64,
    ) -> (Value, Result<Reply, Failure>) {
        let request = match self {
            Provider::OpenRouter(p) => Ok(p.request(p.body(session, system, tools, messages, max_output))),
            Provider::Bedrock(p) => p.request(p.body(system, tools, messages, max_output)).await,
        };
        let sent = match request {
            Ok(request) => request.send().await,
            // Such as an expired AWS login, which the user may renew meanwhile.
            Err(e) => return (Value::Null, Err(Failure::retry(format!("{e:#}")))),
        };
        let response = match sent {
            Ok(response) => response,
            Err(e) => return (Value::Null, Err(Failure::lost(e))),
        };
        let status = response.status().as_u16();
        let after = response.headers().get("retry-after")
            .and_then(|v| v.to_str().ok()?.parse().ok()).map(Duration::from_secs);
        let text = match response.text().await {
            Ok(text) => text,
            Err(e) => return (Value::Null, Err(Failure::lost(e))),
        };
        let Ok(answer) = serde_json::from_str::<Value>(text.trim()) else {
            let failure = if status == 200 {
                Failure::retry("the answer is not JSON")
            } else {
                Failure::from_status(status, &text, after)
            };
            return (Value::String(text), Err(failure));
        };
        let reply = match self {
            Provider::OpenRouter(p) => p.parse(status, &answer, after),
            Provider::Bedrock(p) => p.parse(status, &answer, after),
        };
        (answer, reply)
    }
}

/// Add `extra` to `body`, going into objects that both have.
pub fn merge(body: &mut Value, extra: &Value) {
    match (body, extra) {
        (Value::Object(body), Value::Object(extra)) => {
            for (key, value) in extra {
                merge(body.entry(key).or_insert(Value::Null), value);
            }
        }
        (body, extra) => *body = extra.clone(),
    }
}

/// A client for answers that can take many minutes to start.
pub fn http_client() -> reqwest::Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent("ace-harness")
        .connect_timeout(Duration::from_secs(30))
        .timeout(Duration::from_secs(3600))
        .tcp_keepalive(Duration::from_secs(30))
        .build()
}
