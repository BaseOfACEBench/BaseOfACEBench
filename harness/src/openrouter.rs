//! OpenRouter's chat completions.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

use crate::model::{Failure, Limits, Message, Reply, Stop, Tool, ToolCall, Usage, http_client, merge};

pub struct OpenRouter {
    pub http: reqwest::Client,
    pub base: String,
    pub key: String,
    pub model: String,
    /// The one company that may serve the model. Otherwise it could change during a run.
    pub upstream: String,
    pub effort: Option<String>,
    pub extra: Value,
}

impl OpenRouter {
    pub fn new(
        model: String, upstream: Option<String>, effort: Option<String>, extra: Value, base: Option<String>,
    ) -> Result<Self> {
        Ok(Self {
            http: http_client()?,
            base: base.unwrap_or_else(|| "https://openrouter.ai/api/v1".into()),
            key: std::env::var("OPENROUTER_API_KEY").context("OPENROUTER_API_KEY is not set")?,
            upstream: upstream.context("OpenRouter needs `upstream`, the provider that serves the model")?,
            model,
            effort,
            extra,
        })
    }

    pub async fn limits(&self) -> Result<Limits> {
        let list: Value = self.http.get(format!("{}/models", self.base)).send().await?
            .error_for_status()?.json().await?;
        let Some(model) = list["data"].as_array().into_iter().flatten().find(|m| m["id"] == *self.model) else {
            bail!("OpenRouter has no model {}", self.model);
        };
        let has = |list: &Value, name: &str| list.as_array().is_some_and(|l| l.iter().any(|v| v == name));
        if !has(&model["supported_parameters"], "tools") {
            bail!("{} can't use tools", self.model);
        }
        // Only for the report, so it may fail.
        let hosts = async {
            let url = format!("{}/models/{}/endpoints", self.base, self.model);
            let answer: Value = self.http.get(url).timeout(Duration::from_secs(30)).send().await.ok()?.json().await.ok()?;
            let list = answer["data"]["endpoints"].as_array()?.iter()
                .filter(|e| e["tag"].as_str().is_some_and(|t| t == self.upstream || t.starts_with(&format!("{}/", self.upstream))))
                .map(|e| json!({"host": e["tag"], "precision": e["quantization"]})).collect();
            Some(Value::Array(list))
        }.await;
        Ok(Limits {
            hosts,
            context: model["context_length"].as_u64(),
            output: model["top_provider"]["max_completion_tokens"].as_u64(),
            images: Some(has(&model["architecture"]["input_modalities"], "image")),
        })
    }

    pub fn request(&self, body: Value) -> reqwest::RequestBuilder {
        self.http.post(format!("{}/chat/completions", self.base)).bearer_auth(&self.key).json(&body)
    }

    /// `session` keeps the requests of one conversation together, for caching.
    pub fn body(&self, session: &str, system: &str, tools: &[Tool], messages: &[Message], max_output: u64) -> Value {
        let mut list = vec![json!({"role": "system", "content": system})];
        for message in messages {
            match message {
                Message::User(text) | Message::Mail(text) => list.push(json!({"role": "user", "content": text})),
                Message::Assistant(message) => list.push(message.clone()),
                Message::Tools(results) => {
                    for r in results {
                        list.push(json!({"role": "tool", "tool_call_id": r.id, "content": r.text}));
                    }
                    // Not every provider takes images in tool messages.
                    let images: Vec<Value> = results.iter().filter_map(|r| r.image.as_ref()).map(|i| {
                        let url = format!("data:image/{};base64,{}", i.format, i.base64);
                        json!({"type": "image_url", "image_url": {"url": url}})
                    }).collect();
                    if !images.is_empty() {
                        list.push(json!({"role": "user", "content": images}));
                    }
                }
            }
        }
        let tools: Vec<Value> = tools.iter().map(|t| json!({"type": "function", "function": {
            "name": t.name, "description": t.description, "parameters": t.parameters}})).collect();
        let mut body = json!({
            "model": self.model, "messages": list, "tools": tools, "max_tokens": max_output,
            "session_id": session,
            "provider": {"only": [self.upstream], "allow_fallbacks": false, "require_parameters": true},
        });
        if self.model.starts_with("anthropic/") {
            body["cache_control"] = json!({"type": "ephemeral"}); // The others cache by themselves.
        }
        if let Some(effort) = &self.effort {
            body["reasoning"] = json!({"effort": effort});
        }
        merge(&mut body, &self.extra);
        body
    }

    pub fn parse(&self, status: u16, answer: &Value, after: Option<Duration>) -> Result<Reply, Failure> {
        let choice = &answer["choices"][0];
        // Errors during the answer come with status 200.
        for error in [&answer["error"], &choice["error"]] {
            if !error.is_null() {
                let message = error["message"].as_str().unwrap_or("unknown error");
                let detail = error["metadata"]["raw"].as_str().unwrap_or("");
                if let Some(kind @ ("refusal" | "content_policy_violation")) = error["metadata"]["error_type"].as_str() {
                    return Err(Failure::Refused(format!("{kind}: {message}")));
                }
                let code = error["code"].as_u64().map_or(status, |c| c as u16);
                // A filter stopped the request. A 403 without these is about the key, its budget or the region.
                let found = ["reasons", "flagged_input", "patterns"].map(|k| &error["metadata"][k]);
                let flagged = found.iter().any(|v| match v {
                    Value::Null => false,
                    Value::String(s) => !s.is_empty(),
                    Value::Array(a) => !a.is_empty(),
                    _ => true,
                });
                if code == 403 && flagged {
                    let reasons = if found[0].is_null() { found[2] } else { found[0] };
                    return Err(Failure::Refused(format!("moderation: {message} {reasons}")));
                }
                let code = if code == 200 { 500 } else { code };
                return Err(match Failure::from_status(code, format!("{message} {detail}").trim(), after) {
                    Failure::Retry { why, after, outage, .. } => Failure::Retry { why, after, usage: usage(answer), outage },
                    failure => failure,
                });
            }
        }
        if status != 200 {
            return Err(Failure::from_status(status, &answer.to_string(), after));
        }
        let message = &choice["message"];
        let finish = choice["finish_reason"].as_str().unwrap_or("");
        let native = choice["native_finish_reason"].as_str().unwrap_or("");
        if !message.is_object() || finish == "error" {
            return Err(Failure::Retry { why: "the answer has no message".into(), after, usage: usage(answer), outage: false });
        }
        let refusal = message["refusal"].as_str().filter(|r| !r.is_empty());
        let stop = if finish == "content_filter" || native == "refusal" || refusal.is_some() {
            Stop::Refused(refusal.unwrap_or(if native.is_empty() { finish } else { native }).into())
        } else if finish == "length" {
            Stop::Length
        } else {
            Stop::Done
        };

        let mut keep = json!({"role": "assistant", "content": message["content"]});
        for key in ["tool_calls", "reasoning_details"] {
            if message[key].as_array().is_some_and(|a| !a.is_empty()) {
                keep[key] = message[key].clone();
            }
        }
        if keep.get("reasoning_details").is_none() && message["reasoning"].is_string() {
            keep["reasoning"] = message["reasoning"].clone();
        }
        let mut calls = vec![];
        for call in keep.get_mut("tool_calls").and_then(Value::as_array_mut).into_iter().flatten() {
            let arguments = &mut call["function"]["arguments"];
            let text = arguments.as_str().unwrap_or("");
            let input = if text.trim().is_empty() { Some(json!({})) } else { serde_json::from_str(text).ok() };
            if input.is_none() || text.trim().is_empty() {
                *arguments = "{}".into(); // Providers reject a conversation with invalid JSON in it.
            }
            calls.push(ToolCall {
                id: call["id"].as_str().unwrap_or("").into(),
                name: call["function"]["name"].as_str().unwrap_or("").into(),
                input,
            });
        }
        let text = message["content"].as_str().unwrap_or("").to_string();
        if calls.is_empty() && text.is_empty() {
            keep["content"] = "(no text)".into();
        }
        Ok(Reply {
            message: keep,
            text,
            calls,
            stop,
            usage: usage(answer),
            model: format!("{} by {}", answer["model"].as_str().unwrap_or("?"), answer["provider"].as_str().unwrap_or("?")),
        })
    }
}

fn usage(answer: &Value) -> Usage {
    let usage = &answer["usage"];
    let count = |v: &Value| v.as_u64().unwrap_or(0);
    Usage {
        input: count(&usage["prompt_tokens"]),
        cache_read: count(&usage["prompt_tokens_details"]["cached_tokens"]),
        cache_write: count(&usage["prompt_tokens_details"]["cache_write_tokens"]),
        output: count(&usage["completion_tokens"]),
        cost_usd: usage["cost"].as_f64(),
    }
}
