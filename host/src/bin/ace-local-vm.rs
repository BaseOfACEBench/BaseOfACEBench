//! Run one agent VM on this machine, isolated from the network and the host.
//!
//! The guest gets a throwaway disk, a read-only task directory, SSH from this host,
//! and a connection to the package proxy. Nothing else.

use std::{
    collections::BTreeMap,
    fmt,
    fs::{self, File, Permissions},
    io::{self, Write},
    net::TcpListener,
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Child, Command, ExitStatus, Stdio, exit},
    sync::atomic::{AtomicI32, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use clap::Parser;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

const MAX_SUBMISSION: u64 = 64 << 20;
const CACHE_ADDR: &str = "10.0.2.100:8080"; // Must match ace.packageCache in nix/agent.nix.

/// Run one agent VM on this machine, isolated from the network and the host.
#[derive(Parser)]
struct Args {
    /// Public task directory
    #[arg(long)]
    task: PathBuf,
    /// New directory for logs and results
    #[arg(long)]
    run_dir: PathBuf,
    /// MiB
    #[arg(long, default_value = "4096")]
    memory: String,
    #[arg(long, default_value = "4")]
    cores: String,
    /// Virtual disk size
    #[arg(long, default_value = "20G")]
    disk: String,
    /// Also remove the package proxy
    #[arg(long)]
    no_network: bool,
    /// Command to run in the VM (default: a shell)
    command: Vec<String>,
}

/// The signal that asked us to stop, or 0. Only noted, so that the VM is always stopped too.
static SIGNAL: AtomicI32 = AtomicI32::new(0);

extern "C" fn note(signal: i32) {
    SIGNAL.store(signal, Ordering::Relaxed);
}

fn note_signals() {
    for signal in [libc::SIGTERM, libc::SIGINT, libc::SIGHUP] {
        // SAFETY: the handler only stores a number. What we were told to ignore, as with nohup, stays ignored.
        unsafe {
            if libc::signal(signal, note as extern "C" fn(i32) as libc::sighandler_t) == libc::SIG_IGN {
                libc::signal(signal, libc::SIG_IGN);
            }
        }
    }
}

#[derive(Debug)]
struct Stopped(i32);

impl fmt::Display for Stopped {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "stopped by signal {}", self.0)
    }
}

impl std::error::Error for Stopped {}

fn pause(time: Duration) -> Result<()> {
    sleep(time);
    match SIGNAL.load(Ordering::Relaxed) {
        0 => Ok(()),
        signal => Err(Stopped(signal).into()),
    }
}

/// A process that doesn't outlive this value.
struct Process {
    name: &'static str,
    child: Child,
}

impl Process {
    fn start(name: &'static str, command: &mut Command) -> Result<Self> {
        Ok(Self { name, child: command.spawn().with_context(|| format!("starting {name}"))? })
    }

    /// Wait for its end, or a signal to us, or for `keep_going` to say no.
    fn finish(mut self, keep_going: impl Fn() -> bool) -> Result<Option<ExitStatus>> {
        loop {
            if let Some(status) = self.child.try_wait()? {
                return Ok(Some(status));
            }
            if !keep_going() {
                return Ok(None);
            }
            pause(Duration::from_millis(20))?;
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn run(name: &'static str, command: &mut Command) -> Result<ExitStatus> {
    Ok(Process::start(name, command)?.finish(|| true)?.expect("nothing else ends it"))
}

fn wait_for(what: &str, mut ready: impl FnMut() -> Result<bool>, processes: &mut [Process], timeout: u64) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout);
    while !ready()? {
        for process in &mut *processes {
            if let Some(status) = process.child.try_wait()? {
                bail!("{} exited early: {status}", process.name);
            }
        }
        ensure!(Instant::now() < deadline, "timed out waiting for {what}");
        pause(Duration::from_millis(250))?;
    }
    Ok(())
}

fn sha1(path: &Path) -> Result<String> {
    let mut hash = Sha1::new();
    File::open(path).and_then(|mut file| io::copy(&mut file, &mut hash)).with_context(|| path.display().to_string())?;
    Ok(format!("{:x}", hash.finalize()))
}

/// The files that task.json names. A game with discs has several, and so does the BIOS of the DS.
fn task_files(spec: &Value) -> Vec<&Value> {
    let list = |value: &'_ Value| -> usize { value.as_array().map_or(0, Vec::len) };
    let (rom, bios) = (&spec["rom"], &spec["bios"]);
    let mut files = vec![rom];
    files.extend((0..list(&rom["files"])).map(|i| &rom["files"][i]));
    match bios {
        Value::Null => {}
        Value::Array(several) => files.extend(several),
        one => files.push(one),
    }
    files
}

/// Everything that defines this run. Refuses a task whose files are not the right ones.
fn describe(task: &Path, args: &Args, image: &str) -> Result<Value> {
    let spec: Value = serde_json::from_slice(&fs::read(task.join("task.json"))?).context("task.json")?;
    let mut files = BTreeMap::new();
    for entry in fs::read_dir(task)? {
        let entry = entry?;
        files.insert(entry.file_name().to_string_lossy().into_owned(), sha1(&entry.path())?);
    }
    for file in task_files(&spec) {
        let name = file["file"].as_str().context("task.json has a file without a name")?;
        let hash = file["sha1"].as_str().with_context(|| format!("task.json has no sha1 for {name}"))?;
        ensure!(files.get(name).is_some_and(|found| *found == hash.to_lowercase()),
            "{name} is missing or is not the file that task.json names");
    }
    Ok(json!({"task": spec, "files_sha1": files, "image": image, "memory_mib": args.memory,
        "cores": args.cores, "disk": args.disk, "package_proxy": !args.no_network,
        "command": args.command}))
}

fn env(name: &str) -> Result<String> {
    std::env::var(name).with_context(|| name.to_string())
}

/// Both of a process's outputs, to a new file.
fn log_to<'a>(command: &'a mut Command, path: &Path) -> Result<&'a mut Command> {
    let file = File::create(path)?;
    Ok(command.stdin(Stdio::null()).stdout(file.try_clone()?).stderr(file))
}

/// Returns the status of the command in the VM.
fn launch(args: &Args) -> Result<i32> {
    let task = args.task.canonicalize().with_context(|| args.task.display().to_string())?;
    let task_name = task.to_str().context("task path must be UTF-8")?;
    ensure!(task.join("task.json").is_file(), "{task_name} has no task.json");
    ensure!(!task_name.contains(','), "task path must not contain a comma");
    let image = env("ACE_IMAGE")?;
    let definition = describe(&task, args, &image)?;
    if let Some(parent) = args.run_dir.parent() {
        fs::create_dir_all(parent)?;
    }
    // Fails if it exists: runs are never overwritten.
    fs::create_dir(&args.run_dir).with_context(|| args.run_dir.display().to_string())?;
    let run_dir = args.run_dir.canonicalize()?;
    fs::write(run_dir.join("run.json"), format!("{definition:#}\n"))?;

    // Short path: Unix socket names are limited to about 100 bytes.
    let tmp = tempfile::Builder::new().prefix("ace-").tempdir()?;
    let in_tmp = |name: &str| tmp.path().join(name);
    // After `tmp`, so that they end before it is removed.
    let mut processes = vec![];

    let key = in_tmp("key");
    let made = run("ssh-keygen", Command::new("ssh-keygen").args(["-q", "-t", "ed25519", "-N", "", "-C", "", "-f"]).arg(&key))?;
    ensure!(made.success(), "ssh-keygen failed: {made}");
    let public_key = fs::read_to_string(in_tmp("key.pub"))?;

    let mut forward = String::new();
    if !args.no_network {
        let socket = in_tmp("cache.sock");
        processes.push(Process::start("package proxy", log_to(
            Command::new("ace-cache-proxy").arg("--socket").arg(&socket).args(["--store-paths", &env("ACE_STORE_PATHS")?])
                .arg("--log").arg(run_dir.join("network.jsonl")),
            &run_dir.join("proxy.log"))?)?);
        wait_for("package proxy", || Ok(socket.exists()), &mut processes, 600)?;
        forward = format!(",guestfwd=tcp:{CACHE_ADDR}-cmd:{} STDIO UNIX-CONNECT:{}", env("ACE_SOCAT")?, socket.display());
    }

    let disk = in_tmp("disk.qcow2");
    let made = run("qemu-img", Command::new("qemu-img").args(["create", "-q", "-f", "qcow2", "-F", "raw", "-b", &image])
        .arg(&disk).arg(&args.disk))?;
    ensure!(made.success(), "qemu-img failed: {made}");
    let nvram = in_tmp("vars.fd");
    fs::copy(env("ACE_OVMF_VARS")?, &nvram)?;
    fs::set_permissions(&nvram, Permissions::from_mode(0o600))?;

    let port = TcpListener::bind("127.0.0.1:0")?.local_addr()?.port().to_string();
    // restrict=on drops everything the guest sends, except to the two
    // explicit forwards: SSH in from this host, and the package proxy out.
    let net = format!("user,id=net0,restrict=on,ipv6=off,hostfwd=tcp:127.0.0.1:{port}-:22{forward}");
    processes.push(Process::start("VM", log_to(Command::new("setpriv").args([
        "--no-new-privs", "qemu-system-x86_64", "-machine", "q35,accel=kvm", "-cpu", "host",
        "-m", &args.memory, "-smp", &args.cores, "-nodefaults", "-display", "none",
        // Not elevateprivileges=deny: it blocks setsid(), which QEMU needs to
        // start socat. setpriv above covers privilege elevation instead.
        "-sandbox", "on,obsolete=deny",
        "-drive", &format!("if=pflash,format=raw,readonly=on,file={}", env("ACE_OVMF_CODE")?),
        "-drive", &format!("if=pflash,format=raw,file={}", nvram.display()),
        "-drive", &format!("if=virtio,format=qcow2,file={}", disk.display()),
        "-netdev", &net, "-device", "virtio-net-pci,netdev=net0",
        "-device", "virtio-rng-pci",
        "-virtfs", &format!("local,path={task_name},mount_tag=task,security_model=none,readonly=on"),
        "-smbios", &format!("type=11,value=io.systemd.credential:ace.ssh-key={}", public_key.trim()),
        "-serial", &format!("file:{}", run_dir.join("console.log").display()),
    ]), &run_dir.join("qemu.log"))?)?);

    let ssh = || {
        let mut ssh = Command::new("ssh");
        ssh.args(["-F", "none", "-p", &port, "-o", "IdentitiesOnly=yes",
            "-o", "IdentityAgent=none", "-o", "StrictHostKeyChecking=no",
            "-o", "UserKnownHostsFile=/dev/null", "-o", "LogLevel=ERROR",
            "-o", "ConnectTimeout=5", "-i"]).arg(&key).arg("agent@127.0.0.1");
        ssh
    };
    wait_for("SSH", || {
        Ok(run("ssh", ssh().arg("true").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()))?.success())
    }, &mut processes, 900)?;
    eprintln!("VM ready. Logs: {}", run_dir.display());

    let status = run("ssh", ssh().args(&args.command))?;

    // ~/submission is the only thing that leaves the VM. It is untrusted, so it
    // stays packed. The guest could ignore the limit, so it is also checked here.
    let got = in_tmp("submission.tar");
    let size = || fs::metadata(&got).map_or(0, |m| m.len());
    let pack = format!("test -d submission && tar -C submission -c . | head -c {}", MAX_SUBMISSION + 1);
    Process::start("ssh", ssh().arg(pack).stdin(Stdio::null()).stdout(File::create(&got)?))?.finish(|| size() <= MAX_SUBMISSION)?;
    if size() > MAX_SUBMISSION {
        eprintln!("submission is too large, ignored");
    } else if size() > 0 {
        let saved = run_dir.join("submission.tar");
        fs::copy(&got, &saved)?;
        eprintln!("Saved {}", saved.display());
    }
    while processes.pop().is_some() {} // The VM first, as it uses the proxy.
    Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
}

fn main() {
    note_signals();
    let status = launch(&Args::parse()).unwrap_or_else(|e| {
        let _ = writeln!(io::stderr(), "{e:#}");
        e.downcast_ref::<Stopped>().map_or(1, |stopped| 128 + stopped.0)
    });
    exit(status);
}
