//! The task's container. Whoever started this program runs the commands there and answers on
//! standard input, so this program needs no access to the container or to a container engine.

use std::{collections::HashMap, sync::{Arc, Mutex, atomic::{AtomicU64, Ordering}}, time::Duration};

use anyhow::{Context, Result, anyhow, bail};
use base64::{Engine, prelude::BASE64_STANDARD};
use serde_json::{Value, json};
use tokio::{io::{BufReader, Lines, Stdin}, sync::oneshot};

use crate::model::Image;

const MAX_IMAGE: usize = 5 << 20;

/// `alive <group>`: whether a process group has a process that still runs. `kill -0` also counts dead ones that
/// nobody has collected, and containers often have nobody who does.
const ALIVE: &str = r#"alive() { for s in /proc/[0-9]*/stat; do { read -r l < $s; } 2>/dev/null || continue; g=$1; \
    set -- ${l##*) }; [ "$3" = "$g" ] && [ "$1" != Z ] && return 0; set -- $g; done; return 1; }"#;

type Waiting = Arc<Mutex<Option<HashMap<u64, oneshot::Sender<Value>>>>>;

pub struct Container {
    waiting: Waiting,
    next: AtomicU64,
    /// Has the process ID of each job, to stop it, and the submissions that are being graded.
    pub folder: String,
}

pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub code: i64,
}

impl Container {
    pub fn new(mut input: Lines<BufReader<Stdin>>, session: &str) -> Self {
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
        Self { waiting, next: AtomicU64::new(1), folder: format!("/tmp/{session}") }
    }

    /// Whoever started this program has its own time limit. This one is for when that fails.
    async fn request(&self, mut request: Value, seconds: u64) -> Result<Value> {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        request["id"] = id.into();
        let (sender, answer) = oneshot::channel();
        self.waiting.lock().unwrap().as_mut().context("lost the container")?.insert(id, sender);
        send(&request);
        let Ok(answer) = tokio::time::timeout(Duration::from_secs(seconds), answer).await else {
            if let Some(waiting) = self.waiting.lock().unwrap().as_mut() {
                waiting.remove(&id);
            }
            bail!("no answer from the container");
        };
        let answer = answer.context("lost the container")?;
        match answer["error"].as_str() {
            Some(error) => Err(anyhow!("{error}")),
            None => Ok(answer),
        }
    }

    /// Run a command, and end it in the container too when its time is up.
    pub async fn exec(&self, command: &str, seconds: u64) -> Result<Output> {
        self.exec_raw(&limited(command, seconds), seconds).await
    }

    /// The same, but `kill` can end it. `start_in` is made if it isn't there.
    pub async fn exec_job(&self, id: u64, start_in: &str, command: &str, seconds: u64) -> Result<Output> {
        let (folder, command) = (&self.folder, limited(command, seconds));
        self.exec_raw(&format!("mkdir -p {folder} {start_in}; cd {start_in}; echo $$ > {folder}/{id}; exec {command}"), seconds).await
    }

    /// Where a job's output is, from its start on. It stays there, because the agent may look at any time.
    pub fn output_file(&self, id: u64) -> String {
        format!("{}/{id}.txt", self.folder)
    }

    /// The same for an agent's command. Its output and errors go to one file, in the order in which
    /// they were written. The answer has all of it, or its start and end and the file's name. With `whole`, it
    /// goes on until everything that the command started has ended, unless that left the process group (`setsid`).
    pub async fn exec_saved(
        &self, id: u64, start_in: &str, command: &str, seconds: u64, max: usize, whole: bool,
    ) -> Result<Output> {
        let (folder, half) = (&self.folder, max / 2);
        let (file, command) = (format!("{folder}/{id}"), command.replace('\'', r"'\''"));
        // `timeout` makes the group, but only looks after its own command.
        let rest = if whole {
            format!("{ALIVE}; p=$(cat {file}); while alive $p; do if [ $(date +%s) -ge $end ]; then c=124; \
                kill -- -$p; sleep 2; kill -KILL -- -$p; break; fi; sleep 0.3; done 2>/dev/null; ")
        } else {
            String::new()
        };
        self.exec_raw(&format!("mkdir -p {folder} {start_in}; cd {start_in}; end=$(($(date +%s) + {seconds})); \
            bash -c 'echo $$ > {file}; exec \"$@\"' _ timeout -k 5 {seconds} bash -c '{command}' > {file}.txt 2>&1; \
            c=$?; {rest}n=$(wc -c < {file}.txt); if [ $n -le {max} ]; then cat {file}.txt; else \
            head -c {half} {file}.txt; \
            printf '\\n[... %s bytes left out. All of it is in {file}.txt ...]\\n' $((n - {max})); \
            tail -c {half} {file}.txt; fi; exit $c"), seconds).await
    }

    /// End jobs with everything in their process groups, and wait until they are gone.
    pub async fn kill(&self, jobs: &[u64]) -> Result<()> {
        if jobs.is_empty() {
            return Ok(());
        }
        let jobs: Vec<String> = jobs.iter().map(u64::to_string).collect();
        let (folder, jobs) = (&self.folder, jobs.join(" "));
        // A job that just started may not have written its file yet.
        self.exec(&format!("mkdir -p {folder}; cd {folder}; \
            for j in {jobs}; do for i in $(seq 30); do test -s $j && break; sleep 0.1; done; done; \
            {ALIVE}; for p in $(cat {jobs}); do kill -- -$p || kill $p; done; for p in $(cat {jobs}); do \
            for i in $(seq 70); do alive $p || break; sleep 0.1; done; alive $p && kill -KILL -- -$p; done; true"), 60).await?;
        Ok(())
    }

    async fn exec_raw(&self, command: &str, seconds: u64) -> Result<Output> {
        let answer = self.request(json!({"exec": command, "timeout_seconds": seconds + 30}), seconds + 60).await?;
        let text = |name: &str| answer[name].as_str().unwrap_or("").to_string();
        Ok(Output { stdout: text("stdout"), stderr: text("stderr"), code: answer["code"].as_i64().unwrap_or(-1) })
    }

    /// `path` is relative to `start_in`, unless it starts with `/` or `~/`.
    pub async fn image(&self, path: &str, start_in: &str) -> Result<Image> {
        let mut full = path.to_string();
        if !path.starts_with('/') {
            let (folder, rest) = path.strip_prefix("~/").map_or((start_in, path), |rest| (".", rest));
            let command = format!("mkdir -p {folder}; cd {folder}; printf %s \"$PWD/\"'{}'", rest.replace('\'', r"'\''"));
            full = self.exec(&command, 60).await?.stdout;
        }
        let answer = self.request(json!({"read": full}), 120).await
            .map_err(|e| anyhow!("{e:#} Is there a file {full:?}? The path can also start with `~/`."))?;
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

fn limited(command: &str, seconds: u64) -> String {
    format!("timeout -k 5 {seconds} bash -c '{}'", command.replace('\'', r"'\''"))
}

/// One line of JSON to whoever started this program.
pub fn send(message: &Value) {
    println!("{message}");
}
