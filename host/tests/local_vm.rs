//! The VM launcher, with pretend versions of the programs it starts. `nix run .#isolation-test` uses real ones.

use std::{
    fs::{self, Permissions},
    os::unix::fs::PermissionsExt,
    path::PathBuf,
    process::{Command, Output, Stdio},
    thread,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sha1::{Digest, Sha1};

const TOOLS: [(&str, &str); 5] = [
    ("ssh-keygen", r#"for key; do :; done; echo private > "$key"; echo public > "$key.pub""#),
    ("qemu-img", "exit 0"),
    ("ace-cache-proxy", r#"echo $$ > "$STUBS/proxy.pid"; : > "$2"; exec sleep 600"#),
    ("setpriv", r#"echo "$@" > "$STUBS/vm.args"; echo $$ > "$STUBS/vm.pid"; exec sleep 600"#),
    // The last argument is the command.
    ("ssh", r#"for command; do :; done
case "$command" in
    "test -d submission"*) cat "$STUBS/submission" 2> /dev/null;;
    *) exec sh -c "$command";;
esac"#),
];

struct Setup(tempfile::TempDir);

fn setup() -> Setup {
    let s = Setup(tempfile::tempdir().unwrap());
    for folder in ["bin", "tmp", "task"] {
        fs::create_dir(s.path(folder)).unwrap();
    }
    for (name, script) in TOOLS {
        let path = s.path("bin").join(name);
        fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(s.path("vars"), "").unwrap();
    s
}

impl Setup {
    fn path(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }

    fn file(&self, name: &str) -> Value {
        fs::write(self.path("task").join(name), name).unwrap();
        json!({"file": name, "sha1": format!("{:X}", Sha1::digest(name))})
    }

    fn task(&self, spec: &Value) {
        fs::write(self.path("task/task.json"), spec.to_string()).unwrap();
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_ace-local-vm"));
        command.arg("--task").arg(self.path("task")).arg("--run-dir").arg(self.path("runs/1")).args(args)
            .env("PATH", format!("{}:{}", self.path("bin").display(), std::env::var("PATH").unwrap()))
            .env("STUBS", self.0.path()).env("TMPDIR", self.path("tmp"))
            .envs([("ACE_IMAGE", "image"), ("ACE_SOCAT", "socat"), ("ACE_STORE_PATHS", "paths"), ("ACE_OVMF_CODE", "code")])
            .env("ACE_OVMF_VARS", self.path("vars"));
        command
    }

    fn run(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// Nothing it started still runs, and its temporary files are gone.
    fn assert_clean(&self) {
        for name in ["vm.pid", "proxy.pid"] {
            if let Ok(pid) = fs::read_to_string(self.path(name)) {
                assert!(!PathBuf::from(format!("/proc/{}", pid.trim())).exists(), "{name} still runs");
            }
        }
        assert_eq!(fs::read_dir(self.path("tmp")).unwrap().count(), 0);
    }
}

#[test]
fn runs_a_command_and_keeps_the_submission() {
    let s = setup();
    s.task(&json!({"rom": s.file("game")}));
    fs::write(s.path("submission"), "packed").unwrap();
    let output = s.run(&["--memory", "123", "--", "echo hello; exit 7"]);
    assert_eq!((output.status.code(), &output.stdout[..]), (Some(7), &b"hello\n"[..]), "{output:?}");
    assert_eq!(fs::read(s.path("runs/1/submission.tar")).unwrap(), b"packed");
    let run: Value = serde_json::from_slice(&fs::read(s.path("runs/1/run.json")).unwrap()).unwrap();
    assert_eq!((&run["memory_mib"], &run["package_proxy"], &run["image"]), (&json!("123"), &json!(true), &json!("image")));
    assert_eq!(run["command"], json!(["echo hello; exit 7"]));
    let vm = fs::read_to_string(s.path("vm.args")).unwrap();
    assert!(vm.contains("restrict=on") && vm.contains("guestfwd="), "{vm}");
    s.assert_clean();

    // Runs are never overwritten.
    let output = s.run(&["--", "true"]);
    assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).contains("exists"));
}

#[test]
fn no_network_leaves_out_the_proxy() {
    let s = setup();
    s.task(&json!({"rom": s.file("game")}));
    assert!(s.run(&["--no-network", "--", "true"]).status.success());
    assert!(!s.path("proxy.pid").exists() && !s.path("runs/1/submission.tar").exists());
    let vm = fs::read_to_string(s.path("vm.args")).unwrap();
    assert!(vm.contains("restrict=on") && !vm.contains("guestfwd="), "{vm}");
    s.assert_clean();
}

#[test]
fn ignores_big_submissions() {
    let s = setup();
    s.task(&json!({"rom": s.file("game")}));
    // It never ends, as if the guest ignored the limit.
    fs::remove_file(s.path("submission")).ok();
    std::os::unix::fs::symlink("/dev/zero", s.path("submission")).unwrap();
    let output = s.run(&["--", "true"]);
    assert!(output.status.success() && String::from_utf8_lossy(&output.stderr).contains("too large"), "{output:?}");
    assert!(!s.path("runs/1/submission.tar").exists());
    s.assert_clean();
}

#[test]
fn stops_everything_on_a_signal() {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        let s = setup();
        s.task(&json!({"rom": s.file("game")}));
        let mut launcher = s.command(&["--", "touch \"$STUBS/ready\"; exec sleep 600"]).stderr(Stdio::null()).spawn().unwrap();
        let deadline = Instant::now() + Duration::from_secs(300);
        while !s.path("ready").exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(20));
        }
        // SAFETY: a plain call.
        unsafe { libc::kill(launcher.id() as i32, signal) };
        assert_eq!(launcher.wait().unwrap().code(), Some(128 + signal));
        s.assert_clean();
    }
}

#[test]
fn refuses_wrong_files() {
    let s = setup();
    let mut disc = s.file("game.cue");
    disc["files"] = json!([s.file("1.bin"), s.file("2.bin")]);
    let several = json!([s.file("bios7"), s.file("bios9")]);
    for spec in [json!({"rom": disc, "bios": several}), json!({"rom": s.file("game"), "bios": s.file("bios")})] {
        s.task(&spec);
        let names: Vec<_> = if spec["bios"].is_array() {
            vec!["game.cue", "1.bin", "2.bin", "bios7", "bios9"]
        } else {
            vec!["game", "bios"]
        };
        for name in names {
            let path = s.path("task").join(name);
            for wrong in [None, Some("wrong")] {
                fs::remove_file(&path).unwrap();
                if let Some(wrong) = wrong {
                    fs::write(&path, wrong).unwrap();
                }
                let output = s.run(&["--", "true"]);
                assert!(!output.status.success() && String::from_utf8_lossy(&output.stderr).starts_with(&format!("{name} is missing")), "{output:?}");
                assert!(!s.path("runs/1").exists());
                fs::write(&path, name).unwrap();
            }
        }
    }
    assert!(s.run(&["--", "true"]).status.success());
}
