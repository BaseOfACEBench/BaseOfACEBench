//! A stalled command is stopped, and a slow one is not. Limits are lowered to keep this short.

use std::{
    env, fs,
    io::Write,
    path::Path,
    process::{Command, Output, Stdio},
    thread::sleep,
    time::{Duration, Instant},
};

fn watched(folder: &Path, command: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ace-run-unless-stalled"));
    c.arg("progress").args(command).current_dir(folder).env("ACE_MAX_BUSY", "4").env("ACE_MAX_IDLE", "4").stdout(Stdio::null());
    c
}

fn folder(name: &str) -> std::path::PathBuf {
    let folder = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    folder
}

/// Runs `worker` below, in a process of its own.
fn work(kind: &str) -> Output {
    let me = env::current_exe().unwrap();
    watched(&folder(kind), &[me.to_str().unwrap(), "--ignored", "--exact", "worker"]).env("WORK", kind).output().unwrap()
}

fn spin(time: Duration) {
    let cpu = || {
        let mut now = libc::timespec { tv_sec: 0, tv_nsec: 0 };
        // SAFETY: `now` is valid for the call.
        unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut now) };
        Duration::new(now.tv_sec as u64, now.tv_nsec as u32)
    };
    let end = cpu() + time;
    while cpu() < end {}
}

#[test]
#[ignore = "what the other tests run"]
fn worker() {
    match env::var("WORK").as_deref() {
        Ok("busy") => spin(Duration::from_secs(600)),
        // Frozen, but not quite asleep.
        Ok("frozen") => loop {
            sleep(Duration::from_millis(50));
            spin(Duration::from_millis(1));
        },
        // More work than the limit in total, but with progress in between.
        Ok("slow") => for _ in 0..4 {
            spin(Duration::from_secs(2));
            fs::File::options().append(true).create(true).open("progress").unwrap().write_all(b"x").unwrap();
        },
        _ => {}
    }
}

fn assert_stalled(output: Output) {
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("stalled"), "{output:?}");
}

#[test]
fn stops_busy() {
    assert_stalled(work("busy"));
}

#[test]
fn stops_frozen() {
    assert_stalled(work("frozen"));
}

#[test]
fn stops_asleep() {
    assert_stalled(watched(&folder("asleep"), &["sleep", "600"]).output().unwrap());
}

#[test]
fn lets_slow_work_finish() {
    let output = work("slow");
    assert!(output.status.success() && output.stderr.is_empty(), "{output:?}");
}

#[test]
fn passes_on_the_status() {
    assert_eq!(watched(&folder("status"), &["sh", "-c", "exit 3"]).status().unwrap().code(), Some(3));
}

/// If it is stopped itself, it must not leave the command behind.
#[test]
fn stops_the_command_too() {
    let folder = folder("stopped");
    let mut watcher = watched(&folder, &["sh", "-c", "echo $$ > pid; exec sleep 600"]).stderr(Stdio::null()).spawn().unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    let wait = || {
        assert!(Instant::now() < deadline);
        sleep(Duration::from_millis(50));
    };
    let pid = loop {
        match fs::read_to_string(folder.join("pid")) {
            Ok(pid) if pid.ends_with('\n') => break pid.trim().to_string(),
            _ => wait(),
        }
    };
    // SAFETY: a plain call.
    unsafe { libc::kill(watcher.id() as i32, libc::SIGTERM) };
    assert!(!watcher.wait().unwrap().success());
    // Something else may have to collect the dead process.
    let state = || fs::read_to_string(format!("/proc/{pid}/stat")).ok().and_then(|s| s.rsplit_once(") ")?.1.chars().next());
    while !matches!(state(), None | Some('Z' | 'X')) {
        wait();
    }
}
