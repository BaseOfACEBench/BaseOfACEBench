//! The task's container. Whoever started this program runs the commands there and answers on
//! standard input, so this program needs no access to the container or to a container engine.

use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}}};

use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use tokio::{io::{BufReader, Lines, Stdin}, sync::oneshot};

use crate::model::Image;

const MAX_IMAGE: usize = 5 << 20;

type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Value>>>>>;

pub struct Container {
    waiting: Waiting,
    next: AtomicU64,
}

pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: i64,
}

impl Container {
    pub fn new(mut input: Lines<BufReader<Stdin>>) -> Self {
        let waiting: Waiting = Arc::new(Mutex::new(Some(HashMap::new())));
        let answers = waiting.clone();
        tokio::spawn(async move {
            while let Ok(Some(line)) = input.next_line().await {
                let Ok(answer) = serde_json::from_str::<Value>(&line) else { continue };
                let sender = answers.lock().unwrap().as_mut()
                    .and_then(|w| w.remove(&answer["id"].as_u64()?));
                if let Some(sender) = sender {
                    let _ = sender.send(answer);
                }
            }
            answers.lock().unwrap().take(); // Nobody will answer, so all requests fail.
        });
        Self { waiting, next: AtomicU64::new(1) }
    }

    async fn request(&self, mut request: Value) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        request["id"] = id.into();
        let (sender, answer) = oneshot::channel();
        self.waiting.lock().unwrap().as_mut().context("lost the container")?.insert(id, sender);
        send(&request);
        let answer = answer.await.context("lost the container")?;
        match answer["error"].as_str() {
            Some(error) => Err(anyhow!("{error}")),
            None => Ok(answer),
        }
    }

    /// Run a command, and end it in the container too when its time is up.
    pub async fn exec(&self, command: &str, seconds: u64) -> Result<Output> {
        let command = format!("timeout -k 5 {seconds} bash -c '{}'", command.replace('\'', r"'\''"));
        let answer = self.request(json!({"exec": command, "timeout_seconds": seconds + 30})).await?;
        let text = |name: &str| answer[name].as_str().unwrap_or("").to_string();
        Ok(Output { stdout: text("stdout"), stderr: text("stderr"), code: answer["code"].as_i64().unwrap_or(-1) })
    }

    pub async fn image(&self, path: &str) -> Result<Image> {
        let answer = self.request(json!({"read": path})).await?;
        let data = BASE64_STANDARD.decode(answer["base64"].as_str().unwrap_or(""))?;
        let format = if data.starts_with(b"\x89PNG") {
            "png"
        } else if data.starts_with(b"\xff\xd8\xff") {
            "jpeg"
        } else {
            bail!("not a PNG or JPEG file");
        };
        if data.len() > MAX_IMAGE {
            bail!("the image is over 5 MB");
        }
        Ok(Image { format: format.into(), base64: BASE64_STANDARD.encode(data) })
    }
}

/// One line of JSON to whoever started this program.
pub fn send(message: &Value) {
    println!("{message}");
}
