//! Allowlisting proxy in front of a Nix binary cache.
//!
//! This is the agent VM's only network route. It serves packages from one pinned
//! nixpkgs release, plus the runtime dependencies those packages declare. It does
//! not serve sources, other releases, or any other URL.

use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail};
use clap::Parser;
use reqwest::{StatusCode, blocking::{Client, Response}};
use serde_json::json;

const CACHE_INFO: &[u8] = b"StoreDir: /nix/store\nWantMassQuery: 1\nPriority: 40\n";
const GUEST_TIMEOUT: Duration = Duration::from_secs(120);
const UPSTREAM_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_HEAD: usize = 64 << 10;
const MAX_NARINFO: u64 = 1 << 20;

/// Serve one pinned nixpkgs release from a Nix binary cache, and nothing else.
#[derive(Parser)]
struct Args {
    /// Unix socket to listen on
    #[arg(long)]
    socket: PathBuf,
    /// The store paths of the pinned release, one per line
    #[arg(long)]
    store_paths: PathBuf,
    #[arg(long, default_value = "https://cache.nixos.org")]
    upstream: String,
    /// Request log (JSON lines)
    #[arg(long)]
    log: PathBuf,
}

fn all(text: &str, allowed: impl Fn(u8) -> bool) -> bool {
    !text.is_empty() && text.bytes().all(allowed)
}

fn is_hash(text: &str, length: usize) -> bool {
    text.len() == length && all(text, |b| b.is_ascii_digit() || b.is_ascii_lowercase())
}

/// The hash in "/<hash>.narinfo".
fn narinfo_hash(path: &str) -> Option<&str> {
    path.strip_prefix('/')?.strip_suffix(".narinfo").filter(|hash| is_hash(hash, 32))
}

/// "nar/<hash>.nar", perhaps with an extension for its compression.
fn nar_path(path: &str) -> Option<&str> {
    let path = path.strip_prefix('/')?;
    let (hash, extension) = path.strip_prefix("nar/")?.split_once('.')?;
    let compression = extension.strip_prefix("nar")?;
    let known = compression.is_empty()
        || compression.strip_prefix('.').is_some_and(|c| all(c, |b| b.is_ascii_digit() || b.is_ascii_lowercase()));
    (is_hash(hash, 52) && known).then_some(path)
}

/// Which store hashes and archive files may be fetched.
struct Policy {
    hashes: HashSet<String>,
    nars: HashSet<String>,
}

impl Policy {
    fn new(store_paths: &str) -> Self {
        let hashes = store_paths.lines().filter_map(|path| path.rsplit('/').next()?.get(..32));
        Self { hashes: hashes.map(String::from).collect(), nars: HashSet::new() }
    }

    /// An allowed package also allows its own archive and its dependencies.
    fn learn(&mut self, narinfo: &str) -> Result<()> {
        let field = |name| narinfo.lines().filter_map(|l| l.split_once(": ")).find(|(n, _)| *n == name).map(|(_, v)| v);
        self.nars.insert(field("URL").context("a narinfo without a URL")?.into());
        self.hashes.extend(field("References").unwrap_or("").split_whitespace().filter_map(|r| r.get(..32)).map(String::from));
        Ok(())
    }
}

struct Proxy {
    policy: Mutex<Policy>,
    upstream: String,
    client: Client,
    log: Mutex<File>,
}

struct Request {
    method: String,
    path: String,
    /// The guest wants to send another request after this one, and we could read it.
    keep_open: bool,
}

enum Head {
    Request(Request),
    /// Its first line.
    Malformed(String),
    End,
}

/// Bytes after the request's head stay in `buffer`.
fn read_head(guest: &mut UnixStream, buffer: &mut Vec<u8>) -> Result<Head> {
    loop {
        let mut headers = [httparse::EMPTY_HEADER; 64];
        let mut parsed = httparse::Request::new(&mut headers);
        match parsed.parse(buffer) {
            Ok(httparse::Status::Complete(length)) => {
                let header = |name: &str| parsed.headers.iter().find(|h| h.name.eq_ignore_ascii_case(name))
                    .map(|h| String::from_utf8_lossy(h.value).to_ascii_lowercase());
                let asked = header("Connection").unwrap_or_default();
                let persistent = if parsed.version == Some(1) { !asked.contains("close") } else { asked.contains("keep-alive") };
                // We never read a body, so what follows it can't be told apart from it.
                let body = header("Transfer-Encoding").is_some() || header("Content-Length").is_some_and(|l| l != "0");
                let request = Request {
                    method: parsed.method.unwrap_or_default().into(),
                    path: parsed.path.unwrap_or_default().into(),
                    keep_open: persistent && !body,
                };
                buffer.drain(..length);
                return Ok(Head::Request(request));
            }
            Ok(httparse::Status::Partial) if buffer.len() < MAX_HEAD => {}
            _ => {
                let line = buffer.split(|b| *b == b'\n').next().unwrap_or_default();
                return Ok(Head::Malformed(String::from_utf8_lossy(line).trim_end().into()));
            }
        }
        let mut chunk = [0; 4096];
        match guest.read(&mut chunk)? {
            0 => return Ok(Head::End),
            n => buffer.extend_from_slice(&chunk[..n]),
        }
    }
}

/// One request on a connection.
struct Exchange<'a> {
    proxy: &'a Proxy,
    guest: &'a mut UnixStream,
    method: &'a str,
    path: &'a str,
    keep_open: bool,
}

impl Exchange<'_> {
    fn record(&self, status: u16, bytes: u64) -> Result<()> {
        let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
        let path: String = self.path.chars().take(500).collect();
        let entry = json!({"time": time, "method": self.method, "path": path, "status": status, "bytes": bytes});
        self.proxy.log.lock().unwrap().write_all(format!("{entry}\n").as_bytes()).context("writing the log")
    }

    fn head(&mut self, status: u16, content_type: &str, length: u64) -> Result<()> {
        let reason = StatusCode::from_u16(status)?.canonical_reason().unwrap_or_default();
        let connection = if self.keep_open { "keep-alive" } else { "close" };
        Ok(write!(self.guest, "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {length}\r\nConnection: {connection}\r\n\r\n")?)
    }

    fn finish_as(&mut self, status: u16, body: &[u8], content_type: &str) -> Result<()> {
        // Logged first, so that no reply can go unrecorded.
        self.record(status, body.len() as u64)?;
        self.head(status, content_type, body.len() as u64)?;
        if self.method != "HEAD" {
            self.guest.write_all(body)?;
        }
        Ok(())
    }

    fn finish(&mut self, status: u16, body: &[u8]) -> Result<()> {
        self.finish_as(status, body, "text/plain")
    }

    fn answer(&mut self) -> Result<()> {
        if !["GET", "HEAD"].contains(&self.method) {
            self.keep_open = false;
            return self.finish(405, b"not allowed\n");
        }
        if self.path == "/nix-cache-info" {
            return self.finish(200, CACHE_INFO);
        }
        if narinfo_hash(self.path).is_some_and(|hash| self.proxy.policy.lock().unwrap().hashes.contains(hash)) {
            return self.narinfo();
        }
        if nar_path(self.path).is_some_and(|nar| self.proxy.policy.lock().unwrap().nars.contains(nar)) {
            return self.nar();
        }
        // 404 rather than 403: Nix treats it as "not cached" and carries on.
        self.finish(404, b"not available\n")
    }

    /// The path has already matched a strict pattern, and no guest headers are sent.
    fn open(&self) -> reqwest::Result<Response> {
        self.proxy.client.get(format!("{}{}", self.proxy.upstream, self.path)).send()?.error_for_status()
    }

    fn narinfo(&mut self) -> Result<()> {
        let upstream = match self.open() {
            Ok(response) => response,
            Err(e) => {
                let missing = matches!(e.status(), Some(StatusCode::FORBIDDEN | StatusCode::NOT_FOUND));
                return self.finish(if missing { 404 } else { 502 }, b"");
            }
        };
        let mut body = String::new();
        let learned = upstream.take(MAX_NARINFO).read_to_string(&mut body).map_err(anyhow::Error::from)
            .and_then(|_| self.proxy.policy.lock().unwrap().learn(&body));
        match learned {
            Ok(()) => self.finish_as(200, body.as_bytes(), "text/x-nix-narinfo"),
            Err(_) => self.finish(502, b""),
        }
    }

    fn nar(&mut self) -> Result<()> {
        let Ok(mut upstream) = self.open() else { return self.finish(502, b"") };
        let Some(length) = upstream.content_length() else { return self.finish(502, b"") };
        let mut sent = 0;
        let outcome = self.head(200, "application/x-nix-nar", length)
            .and_then(|()| if self.method == "HEAD" { Ok(()) } else { self.copy(&mut upstream, &mut sent) });
        self.record(200, sent)?; // Also when the guest hangs up halfway.
        outcome?;
        if self.method != "HEAD" && sent != length {
            bail!("the upstream sent less than it promised");
        }
        Ok(())
    }

    fn copy(&mut self, upstream: &mut Response, sent: &mut u64) -> Result<()> {
        let mut chunk = vec![0; 1 << 16];
        loop {
            match upstream.read(&mut chunk)? {
                0 => return Ok(()),
                n => {
                    self.guest.write_all(&chunk[..n])?;
                    *sent += n as u64;
                }
            }
        }
    }
}

impl Proxy {
    /// Ends with an error when the guest hangs up, which is routine.
    fn serve(&self, mut guest: UnixStream) -> Result<()> {
        guest.set_read_timeout(Some(GUEST_TIMEOUT))?;
        guest.set_write_timeout(Some(GUEST_TIMEOUT))?;
        let mut buffer = vec![];
        loop {
            match read_head(&mut guest, &mut buffer)? {
                Head::End => return Ok(()),
                Head::Malformed(line) => {
                    let mut exchange = Exchange { proxy: self, guest: &mut guest, method: "", path: &line, keep_open: false };
                    return exchange.finish(400, b"malformed\n");
                }
                Head::Request(Request { method, path, keep_open }) => {
                    let mut exchange = Exchange { proxy: self, guest: &mut guest, method: &method, path: &path, keep_open };
                    exchange.answer()?;
                    if !exchange.keep_open {
                        return Ok(());
                    }
                }
            }
        }
    }
}

fn main() -> Result<()> {
    let args = Args::parse();
    let store_paths = std::fs::read_to_string(&args.store_paths).with_context(|| args.store_paths.display().to_string())?;
    let proxy = Arc::new(Proxy {
        policy: Mutex::new(Policy::new(&store_paths)),
        upstream: args.upstream.trim_end_matches('/').into(),
        // For each step, such as one read, and not for a whole download.
        client: Client::builder().timeout(UPSTREAM_TIMEOUT).build()?,
        log: Mutex::new(File::options().append(true).create(true).open(&args.log).with_context(|| args.log.display().to_string())?),
    });
    let listener = UnixListener::bind(&args.socket).with_context(|| args.socket.display().to_string())?;
    loop {
        let Ok((guest, _)) = listener.accept() else {
            thread::sleep(Duration::from_millis(100)); // Too many connections, most likely.
            continue;
        };
        let proxy = proxy.clone();
        let _ = thread::Builder::new().spawn(move || proxy.serve(guest));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_exact_paths() {
        let (hash, nar) = ("a".repeat(32), "1".repeat(52));
        assert_eq!(narinfo_hash(&format!("/{hash}.narinfo")), Some(&hash[..]));
        for path in ["{}.narinfo", "//{}.narinfo", "/{}.narinfo?x", "/{}.narinfo\n", "/{}a.narinfo", "/x/../{}.narinfo", "/{}.ls"] {
            assert_eq!(narinfo_hash(&path.replace("{}", &hash)), None, "{path}");
        }
        assert_eq!(narinfo_hash(&format!("/{}.narinfo", "A".repeat(32))), None);
        for path in ["nar/{}.nar", "nar/{}.nar.zst"] {
            let path = path.replace("{}", &nar);
            assert_eq!(nar_path(&format!("/{path}")), Some(&path[..]));
        }
        for path in ["/nar/{}.nar.", "/nar/{}.narx", "/nar/{}.nar.zst.x", "/nar/{}.nar.ZST", "/nar/../{}.nar", "/nar/{}1.nar", "/{}.nar"] {
            assert_eq!(nar_path(&path.replace("{}", &nar)), None, "{path}");
        }
    }
}
