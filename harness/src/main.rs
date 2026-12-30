//! The agent loop of BaseOfACEBench. It is the same for every model.
//!
//! It talks to whoever starts it in lines of JSON. The first line on standard input is the
//! `Start` below. After that this program sends `{"id", "exec", "timeout_seconds"}` or
//! `{"id", "read"}` for the container, answered by `{"id", "stdout", "stderr", "code"}`,
//! `{"id", "base64"}` or `{"id", "error"}`. It also sends `{"report"}` whenever that changes.

mod agent;
mod bedrock;
mod container;
mod hub;
mod model;
mod openrouter;
mod prices;
mod tools;

use std::{path::PathBuf, sync::{Arc, Mutex}, time::{Duration, Instant}};

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::{agent::{Agent, Ledger, Report, Shared}, bedrock::{Bedrock, Prices}, container::Container, hub::Hub, model::Provider, openrouter::OpenRouter};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    instruction: String,
    /// The provider and its name for the model, such as `openrouter/openai/gpt-6-sol`.
    model: String,
    log: PathBuf,
    /// The conversation, with more files next to it. If it exists, it is continued.
    state: PathBuf,
    time_limit_seconds: u64,
    /// End as soon as a submission passes.
    until_solved: bool,
    effort: Option<String>,
    budget_usd: Option<f64>,
    /// OpenRouter: the provider that serves the model.
    upstream: Option<String>,
    /// Bedrock.
    region: Option<String>,
    prices: Option<Prices>,
    /// Added to every request, for settings of one model.
    #[serde(default)]
    extra: Value,
    context: Option<u64>,
    images: Option<bool>,
    #[serde(default = "max_output")]
    max_output: u64,
    #[serde(default = "compact_at")]
    compact_at: u64,
    /// How many subagents may run at the same time. With 0 there are none.
    #[serde(default = "subagents")]
    subagents: usize,
    /// For tests.
    base_url: Option<String>,
    #[serde(default = "retry_seconds")]
    retry_seconds: f64,
    /// How long the provider may be down before the run fails.
    #[serde(default = "outage_seconds")]
    outage_seconds: f64,
}

fn max_output() -> u64 {
    64_000
}

fn compact_at() -> u64 {
    200_000
}

fn subagents() -> usize {
    4
}

fn retry_seconds() -> f64 {
    10.0
}

fn outage_seconds() -> f64 {
    7200.0
}

#[tokio::main]
async fn main() {
    let result = run().await;
    if let Err(error) = &result {
        eprintln!("Error: {error:#}");
    }
    // Returning would wait for the next line of input, which may never come.
    std::process::exit(result.is_err().into());
}

async fn run() -> Result<()> {
    let started = Instant::now();
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    let start: Start = serde_json::from_str(&input.next_line().await?.context("no input")?)?;
    let mut ledger: Ledger = agent::load(&start.state)?.unwrap_or_default();
    if ledger.session.is_empty() {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?;
        ledger.session = format!("ace-{:x}-{:x}", now.as_nanos(), std::process::id());
    }
    let container = Container::new(input, &ledger.session);

    let (name, model) = start.model.split_once('/').context("the model has to be <provider>/<model>")?;
    let extra = if start.extra.is_null() { json!({}) } else { start.extra.clone() };
    let (mut prices, mut region) = (Value::Null, Value::Null);
    let provider = match name {
        "openrouter" => Provider::OpenRouter(OpenRouter::new(
            model.into(), start.upstream, start.effort.clone(), extra.clone(), start.base_url.clone())?),
        "bedrock" => {
            if start.context.is_none() {
                bail!("Bedrock doesn't report the size of a model's context, so it needs `context`");
            }
            let mut bedrock = Bedrock::new(
                model.into(), start.region, start.effort.clone(), extra.clone(), start.prices, start.base_url.clone()).await?;
            match bedrock.find_prices(start.base_url.as_deref()).await {
                Ok(found) => prices = json!(found),
                Err(e) if start.budget_usd.is_some() => {
                    bail!("Bedrock doesn't report costs, so a budget needs `prices`. Looking them up failed: {e:#}")
                }
                Err(e) => prices = json!(format!("unknown: {e:#}")),
            }
            region = json!(bedrock.region);
            Provider::Bedrock(bedrock)
        }
        _ => bail!("unknown provider {name:?}. Use openrouter or bedrock."),
    };
    let limits = provider.limits().await.context("looking up the model")?;
    let costs_known = name == "openrouter" || prices.is_array();
    let context = start.context.or(limits.context).unwrap_or(200_000);
    let max_output = start.max_output.min(limits.output.unwrap_or(u64::MAX)).min(context / 4);
    // The same for every model, unless its context is too small for that.
    let compact_at = start.compact_at.min((context - max_output) * 4 / 5);
    let images = start.images.or(limits.images).unwrap_or(true);

    let shared = Arc::new(Shared {
        provider, container, hub: Hub::new(start.subagents), images: images.into(), context, max_output, compact_at,
        budget_usd: start.budget_usd, costs_known,
        time_limit: Duration::from_secs(start.time_limit_seconds),
        until_solved: start.until_solved,
        retry_seconds: start.retry_seconds,
        outage: Duration::from_secs_f64(start.outage_seconds),
        started,
        state_file: start.state,
        session: ledger.session.clone(),
        ledger: Mutex::new(ledger),
        log: Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&start.log)?),
        report: Mutex::new(Report::default()),
        grading: Mutex::new(None),
        solved: Mutex::new(None),
    });
    shared.settings(json!({
        "version": env!("CARGO_PKG_VERSION"), "model": start.model, "effort": start.effort, "extra": extra,
        "context": context, "max_output": max_output, "compact_at": compact_at, "images": images,
        "subagents": start.subagents, "hosts": limits.hosts, "region": region, "prices": prices}))?;
    Agent::run(shared, start.instruction).await
}
