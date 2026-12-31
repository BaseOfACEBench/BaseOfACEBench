//! Run a command, and kill it if it stalls: ace-run-unless-stalled PROGRESS_FILE COMMAND...
//!
//! A time limit would also kill a healthy command on a busy computer. So this counts what the
//! command got to do since PROGRESS_FILE last changed. It has stalled if it used a lot of CPU
//! time since then, or was idle for long: hardly running, nor waiting for a CPU or disk. A frozen
//! BizHawk still wakes up now and then, and on a busy computer it waits for a CPU each time.

use std::{
    collections::HashMap,
    env, fs,
    os::unix::process::{CommandExt, ExitStatusExt},
    path::{Path, PathBuf},
    process::{Child, Command, exit},
    sync::atomic::{AtomicBool, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

const MAX_BUSY: f64 = 180.0; // CPU seconds without progress. Starting BizHawk takes about 10.
const MAX_IDLE: f64 = 20.0;

/// Only noted, so that the command is always killed too.
static STOPPED: AtomicBool = AtomicBool::new(false);

extern "C" fn note(_: i32) {
    STOPPED.store(true, Ordering::Relaxed);
}

fn note_signals() {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only stores a flag. What we were told to ignore, as with nohup, stays ignored.
        unsafe {
            if libc::signal(signal, note as extern "C" fn(i32) as libc::sighandler_t) == libc::SIG_IGN {
                libc::signal(signal, libc::SIG_IGN);
            }
        }
    }
}

/// What a session's threads did since the last look.
#[derive(Default)]
struct Activity {
    /// Seconds, of all threads together.
    ran: f64,
    waited: f64,
    /// A thread waits for a disk.
    disk: bool,
}

/// A thread's state, and its seconds of running and waiting so far, if it is in the session.
fn thread(path: &Path, session: u32) -> Option<(bool, [f64; 2])> {
    let stat = fs::read(path.join("stat")).ok()?;
    let stat = String::from_utf8_lossy(&stat);
    let mut fields = stat.rsplit_once(')')?.1.split_whitespace();
    let disk = fields.next()? == "D";
    if fields.nth(2)?.parse() != Ok(session) {
        return None;
    }
    let times = fs::read_to_string(path.join("schedstat")).ok()?;
    let mut times = times.split_whitespace().map(|t| t.parse::<f64>().ok().map(|t| t / 1e9));
    Some((disk, [times.next()??, times.next()??]))
}

fn activity(session: u32, seen: &mut HashMap<PathBuf, [f64; 2]>) -> Activity {
    let mut total = Activity::default();
    let processes = fs::read_dir("/proc").into_iter().flatten().flatten()
        .filter(|p| p.file_name().to_string_lossy().starts_with(|c: char| c.is_ascii_digit()));
    // Processes and threads can end while we look.
    for entry in processes.filter_map(|p| fs::read_dir(p.path().join("task")).ok()).flatten().flatten() {
        let Some((disk, now)) = thread(&entry.path(), session) else { continue };
        let before = seen.insert(entry.path(), now).unwrap_or_default();
        total.ran += (now[0] - before[0]).max(0.0);
        total.waited += (now[1] - before[1]).max(0.0);
        total.disk |= disk;
    }
    total
}

/// Returns the command's exit status, or why it was stopped.
fn watch(child: &mut Child, progress: &str, max_busy: f64, max_idle: f64) -> Result<i32, String> {
    let (mut seen, mut last, mut busy, mut idle, mut then) = (HashMap::new(), None, 0.0, 0.0, Instant::now());
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            return Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)));
        }
        sleep(Duration::from_secs(1));
        if STOPPED.load(Ordering::Relaxed) {
            return Err("stopped".into());
        }
        let passed = then.elapsed().as_secs_f64();
        then = Instant::now();
        let did = activity(child.id(), &mut seen);
        let size = fs::metadata(progress).ok().map(|m| m.len());
        if size != last {
            (last, busy, idle) = (size, 0.0, 0.0);
        } else if did.disk || did.ran + did.waited > 0.3 * passed {
            busy += did.ran;
        } else {
            // At most one second per look, in case this process itself had to wait.
            idle += passed.min(1.0);
        }
        if busy > max_busy || idle > max_idle {
            return Err(format!("stalled: no progress in {busy:.0} s of CPU time and {idle:.0} idle s"));
        }
    }
}

/// The tests lower the limits.
fn limit(name: &str, default: f64) -> f64 {
    env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(default)
}

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let [progress, program, rest @ ..] = &args[..] else {
        eprintln!("usage: ace-run-unless-stalled PROGRESS_FILE COMMAND...");
        exit(2);
    };
    note_signals();
    let mut command = Command::new(program);
    // SAFETY: setsid is safe to call between fork and exec.
    unsafe { command.args(rest).pre_exec(|| if libc::setsid() < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
    let mut child = command.spawn().unwrap_or_else(|e| {
        eprintln!("{program}: {e}");
        exit(127);
    });
    let result = watch(&mut child, progress, limit("ACE_MAX_BUSY", MAX_BUSY), limit("ACE_MAX_IDLE", MAX_IDLE));
    // SAFETY: a plain call. The command leads its own process group.
    unsafe { libc::kill(-(child.id() as i32), libc::SIGKILL) };
    exit(result.unwrap_or_else(|why| {
        eprintln!("{why}");
        1
    }));
}
