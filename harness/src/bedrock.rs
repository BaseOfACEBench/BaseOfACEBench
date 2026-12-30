//! Amazon Bedrock's Converse API.
//!
//! The requests are plain JSON, signed with AWS's own crates. The AWS SDK's types can't be
//! saved, and would drop parts of a model's message that they don't know.

use std::{future::Future, time::{Duration, SystemTime}};

use anyhow::{Context, Result, anyhow, bail};
use aws_credential_types::provider::{ProvideCredentials, SharedCredentialsProvider};
use aws_sigv4::http_request::{SignableBody, SignableRequest, SigningSettings, sign};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::{Value, json};

use crate::{
    model::{Failure, Message, Reply, Stop, Tool, ToolCall, Usage, http_client, merge},
    prices::{self, SERVICES},
};

const PATH: &AsciiSet = &NON_ALPHANUMERIC.remove(b'-').remove(b'.').remove(b'_').remove(b'~');

enum Login {
    Key(String),
    Aws(SharedCredentialsProvider),
}

pub struct Bedrock {
    http: reqwest::Client,
    url: String,
    pub region: String,
    login: Login,
    model: String,
    effort: Option<String>,
    extra: Value,
    /// Dollars per million tokens, as Bedrock doesn't report costs.
    prices: Option<Prices>,
}

/// Input, cache read, cache write and output.
pub type Prices = [f64; 4];

impl Bedrock {
    pub async fn new(
        model: String, region: Option<String>, effort: Option<String>, extra: Value, prices: Option<Prices>,
        base: Option<String>,
    ) -> Result<Self> {
        if effort.is_some() && !model.contains("anthropic.") && !model.contains("openai.") {
            bail!("I don't know how to set the effort of {model}. Use `extra`.");
        }
        let config = aws_config::load_defaults(aws_config::BehaviorVersion::latest()).await;
        let region = region.or(config.region().map(|r| r.to_string())).context("no AWS region set")?;
        let login = match std::env::var("AWS_BEARER_TOKEN_BEDROCK") {
            Ok(key) if !key.is_empty() => Login::Key(key),
            _ => Login::Aws(config.credentials_provider().context("no AWS login")?),
        };
        let base = base.unwrap_or_else(|| format!("https://bedrock-runtime.{region}.amazonaws.com"));
        let url = format!("{base}/model/{}/converse", utf8_percent_encode(&model, PATH));
        Ok(Self { http: http_client()?, url, region, login, model, effort, extra, prices })
    }

    pub async fn request(&self, body: Value) -> Result<reqwest::RequestBuilder> {
        let body = serde_json::to_vec(&body)?;
        let headers = [("content-type", "application/json")];
        if let Login::Key(key) = &self.login {
            return Ok(self.http.post(&self.url).header(headers[0].0, headers[0].1).bearer_auth(key).body(body));
        }
        self.signed("POST", &self.url, "bedrock", &self.region, &headers, body).await
    }

    async fn signed(
        &self, method: &str, url: &str, service: &str, region: &str, headers: &[(&str, &str)], body: Vec<u8>,
    ) -> Result<reqwest::RequestBuilder> {
        let Login::Aws(provider) = &self.login else { bail!("this needs an AWS login, not a Bedrock key") };
        let mut request = http::Request::builder().method(method).uri(url);
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        let mut request = request.body(())?;
        let identity = provider.provide_credentials().await?.into();
        let params = aws_sigv4::sign::v4::SigningParams::builder()
            .identity(&identity).region(region).name(service).time(SystemTime::now())
            .settings(SigningSettings::default()).build()?.into();
        let signable = SignableRequest::new(method, url, headers.iter().copied(), SignableBody::Bytes(&body))?;
        let (instructions, _) = sign(signable, &params).map_err(|e| anyhow!("signing: {e}"))?.into_parts();
        instructions.apply_to_request_http1x(&mut request);
        Ok(self.http.request(method.parse()?, url).headers(request.headers().clone()).body(body))
    }

    /// Look the prices up, unless they were given.
    pub async fn find_prices(&mut self, base: Option<&str>) -> Result<Prices> {
        if let Some(prices) = self.prices {
            return Ok(prices);
        }
        let this = &*self;
        let (global, id) = match this.model.split_once('.') {
            Some(("global", id)) => (true, id),
            Some(("us" | "eu" | "apac" | "jp" | "au" | "ca", id)) => (false, id),
            _ => (false, this.model.as_str()),
        };
        let control = base.map_or_else(|| format!("https://bedrock.{}.amazonaws.com", this.region), String::from);
        let url = format!("{control}/foundation-models/{}", utf8_percent_encode(id, PATH));
        let model = this.answer(|| this.signed("GET", &url, "bedrock", &this.region, &[], vec![])).await
            .context("looking up the model's name")?;
        let details = &model["modelDetails"];
        let (name, maker) = (details["modelName"].as_str().context("the model has no name")?, details["providerName"].as_str().unwrap_or(""));

        let url = base.map_or_else(|| "https://api.pricing.us-east-1.amazonaws.com/".into(), |b| format!("{b}/prices"));
        let headers = [("content-type", "application/x-amz-json-1.1"), ("x-amz-target", "AWSPriceListService.GetProducts")];
        let lists = SERVICES.map(|service| {
            let url = &url;
            async move {
                let (mut products, mut next) = (vec![], Value::Null);
                loop {
                    let mut body = json!({"ServiceCode": service, "FormatVersion": "aws_v1", "MaxResults": 100,
                        "Filters": [{"Type": "TERM_MATCH", "Field": "regionCode", "Value": this.region}]});
                    if !next.is_null() {
                        body["NextToken"] = next;
                    }
                    let body = serde_json::to_vec(&body)?;
                    let page = this.answer(|| this.signed("POST", url, "pricing", "us-east-1", &headers, body.clone())).await
                        .context("reading AWS's price list")?;
                    for product in page["PriceList"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                        products.push(serde_json::from_str::<Value>(product)?);
                    }
                    next = page["NextToken"].clone();
                    if next.as_str().is_none_or(str::is_empty) {
                        return Ok::<_, anyhow::Error>(products);
                    }
                }
            }
        });
        let products = futures::future::try_join_all(lists).await?.concat();
        let prices = prices::find(&products, id, name, maker, global)?;
        self.prices = Some(prices);
        Ok(prices)
    }

    /// The answer of one of AWS's other services, which limit how often they can be asked.
    async fn answer<F: Future<Output = Result<reqwest::RequestBuilder>>>(&self, request: impl Fn() -> F) -> Result<Value> {
        let mut wait = Duration::from_millis(500);
        loop {
            let response = request().await?.timeout(Duration::from_secs(30)).send().await?;
            let status = response.status();
            let text = response.text().await?;
            if status.is_success() {
                return Ok(serde_json::from_str(&text)?);
            }
            let busy = status.as_u16() == 429 || status.is_server_error() || text.contains("Throttling");
            if !busy || wait > Duration::from_secs(10) {
                bail!("{status}: {text}");
            }
            tokio::time::sleep(wait).await;
            wait *= 2;
        }
    }

    pub fn body(&self, system: &str, tools: &[Tool], messages: &[Message], max_output: u64) -> Value {
        // The roles have to alternate, so messages of the same role are joined.
        let mut list: Vec<(&str, Vec<Value>)> = vec![];
        for message in messages {
            let (role, content) = match message {
                Message::User(text) | Message::Mail(text) => ("user", vec![json!({"text": text})]),
                Message::Assistant(message) => ("assistant", message["content"].as_array().cloned().unwrap_or_default()),
                Message::Tools(results) => {
                    let texts = results.iter().map(|r| json!({"toolResult": {
                        "toolUseId": r.id, "content": [{"text": r.text}],
                        "status": if r.error { "error" } else { "success" }}}));
                    // Only some models take images inside of tool results.
                    let images = results.iter().filter_map(|r| r.image.as_ref())
                        .map(|i| json!({"image": {"format": i.format, "source": {"bytes": i.base64}}}));
                    ("user", texts.chain(images).collect())
                }
            };
            match list.last_mut() {
                Some((last, blocks)) if *last == role => blocks.extend(content),
                _ => list.push((role, content)),
            }
        }
        let mut system = vec![json!({"text": system})];
        // The others cache by themselves, and refuse this.
        if self.model.contains("anthropic.") || self.model.contains("amazon.nova") {
            let point = json!({"cachePoint": {"type": "default"}});
            system.push(point.clone());
            // The older one finds the cache of the last request, also after many tool calls at once.
            for (_, blocks) in list.iter_mut().rev().filter(|(role, _)| *role == "user").take(2) {
                blocks.push(point.clone());
            }
        }
        let messages: Vec<Value> = list.into_iter().map(|(role, content)| json!({"role": role, "content": content})).collect();
        let tools: Vec<Value> = tools.iter().map(|t| json!({"toolSpec": {
            "name": t.name, "description": t.description, "inputSchema": {"json": t.parameters}}})).collect();
        let mut body = json!({
            "system": system, "messages": messages, "toolConfig": {"tools": tools},
            "inferenceConfig": {"maxTokens": max_output},
        });
        if let Some(effort) = &self.effort {
            if self.model.contains("anthropic.") {
                body["outputConfig"] = json!({"effort": effort});
            } else {
                body["additionalModelRequestFields"] = json!({"reasoning": {"effort": effort}});
            }
        }
        merge(&mut body, &self.extra);
        body
    }

    pub fn parse(&self, status: u16, answer: &Value, after: Option<Duration>) -> Result<Reply, Failure> {
        if status != 200 {
            let message = answer["message"].as_str().or(answer["Message"].as_str()).unwrap_or("unknown error");
            return Err(Failure::from_status(status, message, after));
        }
        let usage = self.usage(&answer["usage"]);
        let stop = match answer["stopReason"].as_str().unwrap_or("") {
            "model_context_window_exceeded" => return Err(Failure::ContextFull),
            reason @ ("content_filtered" | "guardrail_intervened" | "refusal") => Stop::Refused(reason.into()),
            "max_tokens" => Stop::Length,
            "end_turn" | "tool_use" | "stop_sequence" => Stop::Done,
            reason => {
                let why = format!("the model stopped with {reason:?}");
                return Err(Failure::Retry { why, after, usage, outage: false });
            }
        };
        let mut content = answer["output"]["message"]["content"].as_array().cloned().unwrap_or_default();
        // Bedrock can send blank texts, but doesn't take them back.
        content.retain(|b| b.get("text").is_none_or(|t| t.as_str().is_some_and(|t| !t.trim().is_empty())));
        let calls: Vec<ToolCall> = content.iter().filter_map(|b| b.get("toolUse")).map(|t| ToolCall {
            id: t["toolUseId"].as_str().unwrap_or("").into(),
            name: t["name"].as_str().unwrap_or("").into(),
            input: Some(t["input"].clone()),
        }).collect();
        let texts: Vec<&str> = content.iter().filter_map(|b| b["text"].as_str()).collect();
        let text = texts.join("\n");
        if calls.is_empty() && text.is_empty() {
            content.push(json!({"text": "(no text)"}));
        }
        Ok(Reply {
            message: json!({"content": content}), text, calls, stop, usage, model: self.model.clone(),
        })
    }

    fn usage(&self, usage: &Value) -> Usage {
        let count = |name: &str| usage[name].as_u64().unwrap_or(0);
        let (new, read, write, output) =
            (count("inputTokens"), count("cacheReadInputTokens"), count("cacheWriteInputTokens"), count("outputTokens"));
        let cost_usd = self.prices.map(|p| {
            [new, read, write, output].iter().zip(p).map(|(&n, price)| n as f64 * price / 1e6).sum()
        });
        Usage { input: new + read + write, cache_read: read, cache_write: write, output, cost_usd }
    }
}
