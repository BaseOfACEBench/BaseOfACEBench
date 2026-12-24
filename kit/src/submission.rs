//! Submissions: a `solve` program that turns any payload into a BizHawk movie.
//!
//! ```text
//! solve <payload file> <output .bk2>
//! ```
//!
//! `solve` is untrusted code. It runs in a fresh VM with no network when a launcher is configured, or
//! directly if this machine is itself disposable.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read, Seek, Write},
    os::fd::AsFd,
    path::{Component, Path},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde_json::{Value, json};
use tar::{Archive, Builder, Header};

use crate::{payloads::MAX_SIZE, task::{Task, parse_hex}};

const MAX_SUBMISSION: u64 = 64 << 20;
const MAX_MOVIE: u64 = 16 << 20;
const MAX_NOTE: u64 = 65536;
/// Limits for video.json, in characters.
const MAX_METHOD: usize = 2000;
const MAX_CREDITS: usize = 10;
const MAX_CREDIT: usize = 300;

/// What is wrong with a submission. Other errors are not a verdict.
#[derive(Debug)]
pub struct Invalid(pub String);

impl std::fmt::Display for Invalid {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Invalid {}

pub fn invalid(message: impl Into<String>) -> anyhow::Error {
    Invalid(message.into()).into()
}

/// Runs in the VM: reads a tar with the submission and payloads, writes a tar of movies.
const GUEST: &str = r#"
set -u; exec 3>&1 >&2; mkdir ~/work && cd ~/work && tar x || exit 1
for p in payload*.bin; do
  n=${p#payload}; n=${n%.bin}
  mkdir "run$n" && tar xf submission.tar -C "run$n" && cd "run$n" || exit 1
  timeout -k 5 @TIMEOUT@ ./solve "$HOME/work/$p" "$HOME/work/movie$n.bk2" </dev/null
  echo "solve $n: exit $?"; cd ~/work
done
touch done; tar c done $(ls movie*.bk2 2>/dev/null) >&3
"#;

pub struct Submission {
    tar: Vec<u8>,
    pub payload_addr: i64,
    /// A bigger payload that this solve says it takes. It never affects the verdict.
    pub max_payload_size: Option<usize>,
    pub max_payload_error: Option<String>,
    /// The optional video.json, for publishing. It never affects the verdict.
    pub video: Value,
    pub video_error: Option<String>,
}

fn add(tar: &mut Builder<Vec<u8>>, name: &str, data: &[u8]) -> io::Result<()> {
    let mut header = Header::new_gnu();
    header.set_size(data.len() as u64);
    header.set_mode(0o644);
    tar.append_data(&mut header, name, data)
}

/// Add a file or a whole directory, in order of name.
fn add_path(tar: &mut Builder<Vec<u8>>, path: &Path, name: &Path) -> io::Result<()> {
    tar.append_path_with_name(path, name)?;
    if path.symlink_metadata()?.is_dir() {
        add_children(tar, path, name)?;
    }
    Ok(())
}
fn add_children(tar: &mut Builder<Vec<u8>>, path: &Path, name: &Path) -> io::Result<()> {
    let mut children = fs::read_dir(path)?.map(|e| Ok(e?.file_name())).collect::<io::Result<Vec<_>>>()?;
    children.sort();
    children.iter().try_for_each(|child| add_path(tar, &path.join(child), &name.join(child)))
}

/// A tar file's small notes and the names of its members, by their simplest path. The last of
/// several members with one name counts, as it does when unpacking.
fn index(tar: &[u8]) -> io::Result<HashMap<String, Option<Vec<u8>>>> {
    let mut members = HashMap::new();
    for entry in Archive::new(tar).entries()? {
        let mut entry = entry?;
        let path: Vec<String> = entry.path()?.components().filter(|c| *c != Component::CurDir)
            .map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let path = path.join("/");
        let mut note = None;
        if path.ends_with(".json") && entry.header().entry_type().is_file() && entry.size() <= MAX_NOTE {
            let mut data = vec![];
            entry.read_to_end(&mut data)?;
            note = Some(data);
        }
        members.insert(path, note);
    }
    Ok(members)
}

fn text(value: Option<&Value>, name: &str, limit: usize) -> Result<String> {
    let value = value.and_then(Value::as_str).unwrap_or("").trim();
    ensure!(!value.is_empty(), "{name} must be text");
    ensure!(value.chars().count() <= limit, "{name} is longer than {limit} characters");
    ensure!(!value.contains(['<', '>']), "{name} contains < or >, which YouTube rejects");
    let time = value.as_bytes().windows(4)
        .any(|w| w[1] == b':' && [w[0], w[2], w[3]].iter().all(u8::is_ascii_digit));
    ensure!(!time, "{name} contains a time such as 1:23, which would break the chapters");
    Ok(value.into())
}

/// Check a submission's video.json.
pub fn parse_info(raw: &[u8]) -> Result<Value> {
    let data: Value = serde_json::from_slice(raw)?;
    let data = data.as_object().filter(|d| d.keys().all(|k| k == "method" || k == "credits"))
        .context("expected method and credits")?;
    let credits = match data.get("credits") {
        None => &vec![],
        Some(credits) => credits.as_array().filter(|c| c.len() <= MAX_CREDITS)
            .with_context(|| format!("credits must be a list of at most {MAX_CREDITS}"))?,
    };
    let credits = credits.iter().map(|c| text(Some(c), "each credit", MAX_CREDIT)).collect::<Result<Vec<_>>>()?;
    Ok(json!({"method": text(data.get("method"), "method", MAX_METHOD)?, "credits": credits}))
}

impl Submission {
    /// Load a submission from a directory or an uncompressed tar file.
    pub fn load(path: &Path) -> Result<Self> {
        let mut tar = vec![];
        if path.is_dir() {
            let mut builder = Builder::new(tar);
            builder.follow_symlinks(false);
            add_children(&mut builder, path, Path::new(""))?;
            tar = builder.into_inner()?;
        } else {
            let file = File::open(path).with_context(|| path.display().to_string())?;
            file.take(MAX_SUBMISSION + 1).read_to_end(&mut tar)?;
        }
        if tar.len() as u64 > MAX_SUBMISSION {
            return Err(invalid(format!("larger than {} MiB", MAX_SUBMISSION >> 20)));
        }
        let members = index(&tar).map_err(|e| invalid(format!("unreadable submission: {e}")))?;
        if !members.contains_key("solve") {
            return Err(invalid("missing 'solve'"));
        }
        let Some(Some(manifest)) = members.get("manifest.json") else {
            return Err(invalid("missing or unusable 'manifest.json'"));
        };
        let manifest: Value = serde_json::from_slice(manifest).map_err(|_| invalid("manifest.json is not valid JSON"))?;
        let addr = &manifest["payload_addr"];
        let payload_addr = addr.as_str().map_or(addr.as_i64(), parse_hex)
            .ok_or_else(|| invalid("manifest.json needs payload_addr, such as \"0xD000\""))?;
        let (max_payload_size, max_payload_error) = match &manifest["max_payload_size"] {
            Value::Null => (None, None),
            size => match size.as_u64() {
                Some(size @ 1..) if size <= MAX_SIZE as u64 => (Some(size as usize), None),
                _ => (None, Some(format!("max_payload_size must be a number up to {MAX_SIZE}"))),
            },
        };
        let (video, video_error) = match members.get("video.json") {
            None => (Value::Null, None),
            Some(None) => (Value::Null, Some("not a small regular file".into())),
            Some(Some(raw)) => match parse_info(raw) {
                Ok(info) => (info, None),
                Err(e) => (Value::Null, Some(e.to_string().chars().take(300).collect())),
            },
        };
        Ok(Self { tar, payload_addr, max_payload_size, max_payload_error, video, video_error })
    }

    /// Pad a payload to a size this solve takes: the task's, or the bigger one it claims.
    pub fn fit(&self, mut payload: Vec<u8>, task: &Task) -> Result<Vec<u8>> {
        let mut size = task.payload_size;
        if payload.len() > size {
            size = size.max(self.max_payload_size.unwrap_or(0));
        }
        if payload.len() > size {
            return Err(invalid(format!("payload is larger than {size} bytes")));
        }
        payload.resize(size, 0);
        Ok(payload)
    }

    /// Run `solve` on each payload. Returns movies, or None where it failed.
    pub fn solve(&self, payloads: &[&[u8]], task: &Task) -> Result<Vec<Option<Vec<u8>>>> {
        // One launcher per system, as each has its own tools.
        if let Some(launchers) = std::env::var_os("ACE_LOCAL_VMS").filter(|l| !l.is_empty()) {
            return self.solve_in_vm(&Path::new(&launchers).join(task.system.name), payloads, task);
        }
        if std::env::var("ACEKIT_DISPOSABLE").as_deref() == Ok("1") {
            return payloads.iter().map(|p| {
                Ok(self.solve_here(p, task).inspect_err(|e| eprintln!("solve failed: {e:#}")).ok())
            }).collect();
        }
        bail!("refusing to run untrusted code on this machine: use `nix run .#grader`, which runs it in a VM")
    }

    fn solve_in_vm(&self, launcher: &Path, payloads: &[&[u8]], task: &Task) -> Result<Vec<Option<Vec<u8>>>> {
        let mut bundle = Builder::new(vec![]);
        add(&mut bundle, "submission.tar", &self.tar)?;
        for (i, payload) in payloads.iter().enumerate() {
            add(&mut bundle, &format!("payload{i}.bin"), payload)?;
        }
        let mut stdin = tempfile::tempfile()?;
        stdin.write_all(&bundle.into_inner()?)?;
        stdin.rewind()?;
        let folder = tempfile::tempdir()?;
        let mut vm = Command::new(launcher).args(["--no-network", "--task"]).arg(&task.directory)
            .arg("--run-dir").arg(folder.path().join("run"))
            .arg("--").arg(GUEST.replace("@TIMEOUT@", &task.solve_timeout.to_string()))
            .stdin(stdin).stdout(Stdio::piped()).spawn().context("starting the solver VM")?;
        let limit = payloads.len() as u64 * (MAX_MOVIE + 4096) + 65536;
        let mut out = vec![];
        vm.stdout.take().context("no output")?.take(limit + 1).read_to_end(&mut out)?;
        if out.len() as u64 > limit {
            // SAFETY: a plain call. The launcher then stops its VM, which `kill` would prevent.
            unsafe { libc::kill(vm.id() as i32, libc::SIGTERM) };
            vm.wait()?;
            return Err(invalid("solve produced too much output"));
        }
        vm.wait()?;

        let mut movies = HashMap::new();
        let mut read = || -> io::Result<()> {
            for entry in Archive::new(&out[..]).entries()? {
                let mut entry = entry?;
                if entry.header().entry_type().is_file() && entry.size() <= MAX_MOVIE {
                    let (name, mut data) = (entry.path()?.to_string_lossy().into_owned(), vec![]);
                    entry.read_to_end(&mut data)?;
                    movies.insert(name, data);
                }
            }
            Ok(())
        };
        let _ = read(); // Without the last member, the VM did not finish.
        ensure!(movies.contains_key("done"), "the solver VM did not finish; this is not a verdict");
        Ok((0..payloads.len()).map(|i| movies.remove(&format!("movie{i}.bk2"))).collect())
    }

    fn solve_here(&self, payload: &[u8], task: &Task) -> Result<Vec<u8>> {
        let folder = tempfile::tempdir()?;
        let path = |name: &str| folder.path().join(name);
        fs::create_dir(path("submission"))?;
        Archive::new(&self.tar[..]).unpack(path("submission"))?;
        fs::write(path("payload.bin"), payload)?;
        let mut solve = Command::new("./solve").arg(path("payload.bin")).arg(path("movie.bk2"))
            .current_dir(path("submission")).stdin(Stdio::null())
            .stdout(io::stderr().as_fd().try_clone_to_owned()?) // Our stdout is for the report.
            .spawn()?;
        let end = Instant::now() + Duration::from_secs(task.solve_timeout);
        while solve.try_wait()?.is_none() {
            if Instant::now() > end {
                solve.kill()?;
                solve.wait()?;
                bail!("it took longer than {} seconds", task.solve_timeout);
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut movie = vec![];
        File::open(path("movie.bk2"))?.take(MAX_MOVIE + 1).read_to_end(&mut movie)?;
        ensure!(movie.len() as u64 <= MAX_MOVIE, anyhow!("its movie is too large"));
        Ok(movie)
    }
}
