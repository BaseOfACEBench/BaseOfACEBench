//! What runs at the same time: the agents, their mail and their jobs.
//!
//! Everything is behind one lock, so mail can't come between looking for it and waiting for it.
//! Nothing here waits without an end, except an agent that has nothing to do.

use std::{collections::BTreeMap, sync::{Arc, Mutex}, time::{Duration, Instant}};

use tokio::sync::{Notify, oneshot};

use crate::tools::shorten;

pub const MAIN: &str = "main";
pub const FOREVER: Duration = Duration::from_secs(1 << 30);

/// The output of a command, or why there is none.
pub type Outcome = Result<String, String>;

struct Mail {
    text: String,
    /// Whether it ends the waiting for commands. All mail ends `wait`.
    interrupts: bool,
}

#[derive(Default)]
struct Member {
    mail: Vec<Mail>,
    running: bool,
    /// It was told to stop, but may still be waiting for the model's answer.
    stopping: bool,
    notify: Arc<Notify>,
}

impl Member {
    fn active(&self) -> bool {
        self.running && (!self.stopping || !self.mail.is_empty())
    }
}

/// Where a job's output goes.
enum Deliver {
    Call(oneshot::Sender<Outcome>),
    Mail,
    Nobody,
}

struct Job {
    owner: String,
    command: String,
    started: Instant,
    deliver: Deliver,
}

#[derive(Default)]
struct Inner {
    members: BTreeMap<String, Member>,
    jobs: BTreeMap<u64, Job>,
}

pub struct Hub {
    inner: Mutex<Inner>,
    /// How many subagents may run at the same time.
    pub limit: usize,
}

impl Inner {
    fn post(&mut self, to: &str, text: String, interrupts: bool) {
        if let Some(member) = self.members.get_mut(to) {
            member.mail.push(Mail { text, interrupts });
            member.notify.notify_one();
        }
    }

    fn active(&self) -> usize {
        self.members.iter().filter(|(name, m)| *name != MAIN && m.active()).count()
    }
}

impl Hub {
    pub fn new(limit: usize) -> Self {
        let mut inner = Inner::default();
        inner.members.insert(MAIN.into(), Member { running: true, ..Member::default() });
        Self { inner: Mutex::new(inner), limit }
    }

    /// Add a subagent, running or waiting for a message.
    pub fn join(&self, name: &str, running: bool) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        if inner.members.contains_key(name) {
            return Err(format!("There is already an agent {name:?}. Continue it with send_message, or use another name."));
        }
        if running && inner.active() >= self.limit {
            return Err(self.full());
        }
        inner.members.insert(name.into(), Member { running, ..Member::default() });
        Ok(())
    }

    fn full(&self) -> String {
        format!("{} subagents are running, which is the limit. Wait for one, or stop one.", self.limit)
    }

    /// A message from one agent to another. It wakes one that is done.
    pub fn message(&self, from: &str, to: &str, text: &str, interrupts: bool) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        let active = inner.active();
        let Some(member) = inner.members.get_mut(to) else {
            let names: Vec<_> = inner.members.keys().filter(|n| *n != from).cloned().collect();
            return Err(format!("There is no agent {to:?}. There are: {}.", names.join(", ")));
        };
        if from == to {
            return Err("That is you.".into());
        }
        if to != MAIN && !member.active() && active >= self.limit {
            return Err(self.full());
        }
        member.running = true;
        inner.post(to, format!("[Message from {from}]\n{text}"), interrupts);
        Ok(())
    }

    pub fn take_mail(&self, name: &str) -> Vec<String> {
        let mail = std::mem::take(&mut self.inner.lock().unwrap().members.get_mut(name).unwrap().mail);
        mail.into_iter().map(|m| m.text).collect()
    }

    pub fn stopping(&self, name: &str) -> bool {
        self.inner.lock().unwrap().members[name].stopping
    }

    /// Until there is mail or the agent has to stop. False if the time is up first.
    pub async fn wait(&self, name: &str, limit: Duration) -> bool {
        self.wait_for(name, limit, |m| m.stopping || !m.mail.is_empty()).await
    }

    /// The same, but only for mail that may interrupt commands.
    pub async fn wait_for_interrupt(&self, name: &str) {
        self.wait_for(name, FOREVER, |m| m.stopping || m.mail.iter().any(|m| m.interrupts)).await;
    }

    pub async fn wait_for_stop(&self, name: &str, limit: Duration) -> bool {
        self.wait_for(name, limit, |m| m.stopping).await
    }

    async fn wait_for(&self, name: &str, limit: Duration, due: fn(&Member) -> bool) -> bool {
        let end = tokio::time::Instant::now() + limit;
        let notify = self.inner.lock().unwrap().members[name].notify.clone();
        loop {
            // `notify_one` is remembered if it comes between this check and the waiting.
            if due(&self.inner.lock().unwrap().members[name]) {
                return true;
            }
            if tokio::time::timeout_at(end, notify.notified()).await.is_err() {
                return due(&self.inner.lock().unwrap().members[name]);
            }
        }
    }

    /// A subagent is done, and tells the main agent. False if it has new mail and has to go on.
    pub fn finish(&self, name: &str, report: Option<String>) -> bool {
        let mut inner = self.inner.lock().unwrap();
        let member = inner.members.get_mut(name).unwrap();
        member.stopping = false;
        member.running = !member.mail.is_empty();
        let done = !member.running;
        if let Some(report) = report {
            inner.post(MAIN, report, true);
        }
        done
    }

    /// Tell a subagent to stop. Mail that it hasn't read is dropped.
    pub fn stop(&self, name: &str) -> Result<(), String> {
        let mut inner = self.inner.lock().unwrap();
        let member = inner.members.get_mut(name).filter(|_| name != MAIN)
            .ok_or_else(|| format!("There is no subagent {name:?}."))?;
        if !member.running {
            return Err(format!("{name} is not running."));
        }
        member.stopping = true;
        member.mail.clear();
        member.notify.notify_one();
        Ok(())
    }

    /// The stage is over: the main agent stops at the next chance, like a subagent.
    pub fn stop_main(&self) {
        let mut inner = self.inner.lock().unwrap();
        let member = inner.members.get_mut(MAIN).unwrap();
        member.stopping = true;
        member.notify.notify_one();
    }

    pub fn stop_all(&self) {
        let names: Vec<String> = self.inner.lock().unwrap().members.keys().cloned().collect();
        for name in names {
            let _ = self.stop(&name);
        }
    }

    /// Whether mail can still come to the main agent, or is there.
    pub fn busy(&self) -> bool {
        let inner = self.inner.lock().unwrap();
        inner.active() > 0 || !inner.members[MAIN].mail.is_empty() || inner.jobs.values().any(|j| j.owner == MAIN)
    }

    pub fn has_jobs(&self, owner: &str) -> bool {
        self.inner.lock().unwrap().jobs.values().any(|j| j.owner == owner)
    }

    /// `None` if the agent has to stop. In the background, the output comes as mail.
    pub fn start_job(&self, id: u64, owner: &str, command: &str, background: bool) -> Option<oneshot::Receiver<Outcome>> {
        let mut inner = self.inner.lock().unwrap();
        if inner.members[owner].stopping {
            return None;
        }
        let (sender, receiver) = oneshot::channel();
        let deliver = if background { Deliver::Mail } else { Deliver::Call(sender) };
        inner.jobs.insert(id, Job { owner: owner.into(), command: shorten(command, 200), started: Instant::now(), deliver });
        Some(receiver)
    }

    pub fn finish_job(&self, id: u64, outcome: Outcome) {
        let mut inner = self.inner.lock().unwrap();
        let Some(job) = inner.jobs.remove(&id) else { return };
        match job.deliver {
            Deliver::Nobody => {}
            Deliver::Call(sender) => drop(sender.send(outcome)),
            Deliver::Mail => {
                let text = outcome.unwrap_or_else(|e| e);
                let seconds = job.started.elapsed().as_secs();
                inner.post(&job.owner, format!("[Job {id} ended after {seconds} s: {}]\n{text}", job.command), true);
            }
        }
    }

    /// Send a job's output as mail instead. False if it is done, so that its output is there already.
    pub fn detach(&self, id: u64) -> bool {
        let mut inner = self.inner.lock().unwrap();
        inner.jobs.get_mut(&id).map(|job| job.deliver = Deliver::Mail).is_some()
    }

    /// For stopping a job: get its output here, instead of as mail.
    pub fn attach(&self, id: u64, agent: &str) -> Result<oneshot::Receiver<Outcome>, String> {
        let mut inner = self.inner.lock().unwrap();
        let job = inner.jobs.get_mut(&id).filter(|j| agent == MAIN || j.owner == agent)
            .ok_or_else(|| format!("You have no running job {id}."))?;
        let (sender, receiver) = oneshot::channel();
        job.deliver = Deliver::Call(sender);
        Ok(receiver)
    }

    /// The running jobs of one agent, or of all. Nobody will get their output.
    pub fn abandon_jobs(&self, owner: Option<&str>) -> Vec<u64> {
        let mut inner = self.inner.lock().unwrap();
        inner.jobs.iter_mut().filter(|(_, j)| owner.is_none_or(|o| o == j.owner)).map(|(id, job)| {
            job.deliver = Deliver::Nobody;
            *id
        }).collect()
    }

    /// What an agent has to know about the others and its jobs. Empty if there is nothing.
    /// `costs` has what each subagent spent, in words.
    pub fn overview(&self, name: &str, costs: &BTreeMap<String, String>) -> String {
        let inner = self.inner.lock().unwrap();
        let mut lines = vec![];
        if name == MAIN {
            for (agent, member) in inner.members.iter().filter(|(n, _)| *n != MAIN) {
                let state = if member.active() { "running" } else { "done, send_message continues it" };
                lines.push(format!("- agent {agent}: {state}{}", costs.get(agent).map(|c| format!(", {c}")).unwrap_or_default()));
            }
        }
        for (id, job) in inner.jobs.iter().filter(|(_, j)| j.owner == name) {
            lines.push(format!("- job {id}, running for {} s: {}", job.started.elapsed().as_secs(), job.command));
        }
        lines.join("\n")
    }
}
