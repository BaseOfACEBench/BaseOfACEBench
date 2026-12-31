//! The proxy's rules, against a pretend cache.

use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const BIG: usize = 32 << 20;

struct Setup {
    proxy: Child,
    folder: tempfile::TempDir,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = self.proxy.kill();
        let _ = self.proxy.wait();
    }
}

fn wait_until(what: &str, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(300);
    while !ready() {
        assert!(Instant::now() < deadline, "{what}");
        thread::sleep(Duration::from_millis(20));
    }
}

/// Serves the files, and starts a proxy that allows only the package `allowed`.
fn setup(files: HashMap<String, Vec<u8>>, allowed: &str) -> Setup {
    let asked = Arc::new(Mutex::new(vec![]));
    let cache = TcpListener::bind("127.0.0.1:0").unwrap();
    let upstream = format!("http://{}/", cache.local_addr().unwrap());
    let (files, log) = (Arc::new(files), asked.clone());
    thread::spawn(move || for connection in cache.incoming() {
        let (mut connection, files, log) = (connection.unwrap(), files.clone(), log.clone());
        thread::spawn(move || {
            let mut lines = BufReader::new(connection.try_clone().unwrap()).lines().map_while(Result::ok);
            let path = lines.next()?.split(' ').nth(1)?.to_string();
            lines.find(|line| line.is_empty())?;
            log.lock().unwrap().push(path.clone());
            let (status, body) = files.get(&path).map_or(("404 Not Found", &[][..]), |body| ("200 OK", body));
            write!(connection, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).ok()?;
            connection.write_all(body).ok()
        });
    });
    let folder = tempfile::tempdir().unwrap();
    let at = |name: &str| folder.path().join(name);
    fs::write(at("paths"), format!("/nix/store/{allowed}-a\n")).unwrap();
    let proxy = Command::new(env!("CARGO_BIN_EXE_ace-cache-proxy"))
        .arg("--socket").arg(at("s")).arg("--store-paths").arg(at("paths")).arg("--log").arg(at("log"))
        .args(["--upstream", &upstream]).spawn().unwrap();
    wait_until("the proxy did not start", || UnixStream::connect(at("s")).is_ok());
    Setup { proxy, folder, asked }
}

impl Setup {
    fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    /// Everything the proxy replies until it hangs up.
    fn raw(&self, request: &str) -> String {
        let mut guest = UnixStream::connect(self.path("s")).unwrap();
        guest.write_all(request.as_bytes()).unwrap();
        let mut reply = vec![];
        let _ = guest.read_to_end(&mut reply);
        String::from_utf8(reply).unwrap()
    }

    fn expect(&self, status: u16, method: &str, path: &str) -> String {
        let reply = self.raw(&format!("{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n"));
        assert!(reply.starts_with(&format!("HTTP/1.1 {status} ")), "{method} {path}: expected {status}, got {reply}");
        reply.split_once("\r\n\r\n").unwrap().1.into()
    }

    fn log(&self) -> Vec<Value> {
        read_log(&self.path("log"))
    }

    fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

fn read_log(path: &Path) -> Vec<Value> {
    fs::read_to_string(path).unwrap().lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

#[test]
fn serves_only_what_allowed_packages_lead_to() {
    let [a, b, secret, broken] = ["a", "b", "c", "d"].map(|c| c.repeat(32));
    let [nar_a, nar_b, nar_secret] = ["1", "2", "3"].map(|c| format!("nar/{}.nar.zst", c.repeat(52)));
    let files = [
        (format!("/{a}.narinfo"), format!("StorePath: /nix/store/{a}-a\nURL: {nar_a}\nReferences: {b}-b {broken}-d\n")),
        (format!("/{b}.narinfo"), format!("StorePath: /nix/store/{b}-b\nURL: {nar_b}\nReferences: \n")),
        (format!("/{secret}.narinfo"), format!("StorePath: /nix/store/{secret}-source\nURL: {nar_secret}\n")),
        (format!("/{broken}.narinfo"), "nothing useful".into()),
        (format!("/{nar_a}"), "archive a".into()),
        (format!("/{nar_secret}"), "secret".into()),
    ];
    let s = setup(files.into_iter().map(|(path, body)| (path, body.into_bytes())).collect(), &a);

    assert!(s.expect(200, "GET", "/nix-cache-info").starts_with("StoreDir"));
    // Nothing is reachable until an allowed package leads to it.
    s.expect(404, "GET", &format!("/{nar_a}"));
    s.expect(404, "GET", &format!("/{b}.narinfo"));
    assert_eq!(s.asked(), 0);

    assert!(s.expect(200, "GET", &format!("/{a}.narinfo")).contains(&nar_a));
    assert_eq!(s.expect(200, "GET", &format!("/{nar_a}")), "archive a");
    assert_eq!(s.expect(200, "HEAD", &format!("/{nar_a}")), "");
    s.expect(200, "GET", &format!("/{b}.narinfo"));
    // Allowed, but the cache doesn't have it, or has nonsense.
    s.expect(502, "GET", &format!("/{nar_b}"));
    s.expect(502, "GET", &format!("/{broken}.narinfo"));

    let before = s.asked();
    for path in [&format!("/{secret}.narinfo"), &format!("/{nar_secret}"), &format!("/{a}.narinfo?x=1"),
                 &format!("/{a}.narinfo#x"), &format!("/x/../{a}.narinfo"), &format!("/{a}.ls"),
                 &format!("http://example.com/{a}.narinfo"), "http://example.com/", "/"] {
        s.expect(404, "GET", path);
    }
    let methods = ["POST", "PUT", "DELETE", "CONNECT", "OPTIONS", "PATCH", "OTHER"];
    for method in methods {
        s.expect(405, method, &format!("/{a}.narinfo"));
    }
    s.expect(405, "CONNECT", "example.com:443");
    assert!(s.raw("nonsense\r\n\r\n").starts_with("HTTP/1.1 400 "));
    assert_eq!(s.asked(), before, "a refused request reached the cache");

    let log = s.log();
    let refused: Vec<_> = log.iter().filter(|e| e["status"] == 405).map(|e| e["method"].as_str().unwrap()).collect();
    assert_eq!(refused, [&methods[..], &["CONNECT"]].concat());
    assert!(log.iter().any(|e| e["status"] == 400 && e["path"] == "nonsense"));
    assert!(log.iter().any(|e| e["path"] == format!("/{nar_a}") && e["bytes"] == 9));
}

#[test]
fn keeps_connections_open_but_reads_no_bodies() {
    let s = setup(HashMap::new(), &"a".repeat(32));
    let info = "GET /nix-cache-info HTTP/1.1\r\n";
    let replies = |request: String| s.raw(&request).matches("HTTP/1.1 ").count();
    assert_eq!(replies(format!("{info}\r\n{info}\r\n{info}Connection: close\r\n\r\n")), 3);
    // What looks like a second request may be a body.
    assert_eq!(replies(format!("{info}Content-Length: 5\r\n\r\n{info}\r\n")), 1);
    assert_eq!(replies(format!("{info}Transfer-Encoding: chunked\r\n\r\n{info}\r\n")), 1);
    assert_eq!(replies(format!("POST /x HTTP/1.1\r\n\r\n{info}\r\n")), 1);
    assert_eq!(replies("GET /nix-cache-info HTTP/1.0\r\n\r\n".into()), 1);
}

#[test]
fn logs_abandoned_downloads() {
    let (a, nar) = ("a".repeat(32), format!("nar/{}.nar", "1".repeat(52)));
    let s = setup(HashMap::from([
        (format!("/{a}.narinfo"), format!("URL: {nar}\nReferences: \n").into_bytes()),
        (format!("/{nar}"), vec![b'x'; BIG]),
    ]), &a);
    s.expect(200, "GET", &format!("/{a}.narinfo"));
    let mut guest = UnixStream::connect(s.path("s")).unwrap();
    write!(guest, "GET /{nar} HTTP/1.0\r\n\r\n").unwrap();
    guest.read_exact(&mut [0; 1000]).unwrap();
    drop(guest);
    wait_until("the download was not logged", || {
        s.log().iter().any(|e| e["path"] == format!("/{nar}") && (1..BIG as u64).contains(&e["bytes"].as_u64().unwrap()))
    });
}
