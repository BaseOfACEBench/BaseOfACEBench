//! A pretend Google, for tests.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    sync::{Arc, atomic::{AtomicUsize, Ordering}},
};

use serde_json::Value;

pub struct Request {
    pub path: String,
    headers: Vec<(String, String)>,
    pub data: Vec<u8>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> &str {
        self.headers.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v)
    }
}

/// None hangs up instead.
pub struct Reply(Option<String>);

impl Reply {
    pub fn new(status: u16) -> Self {
        Self(Some(format!("HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")))
    }
    pub fn with(self, name: &str, value: &str) -> Self {
        Self(self.0.map(|r| r.replacen("\r\n", &format!("\r\n{name}: {value}\r\n"), 1)))
    }
    pub fn json(status: u16, value: Value) -> Self {
        let body = value.to_string();
        Self(Some(format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())))
    }
    pub fn hang_up() -> Self {
        Self(None)
    }
}

pub struct Server {
    pub url: String,
    count: Arc<AtomicUsize>,
}

impl Server {
    pub fn count(&self) -> usize {
        self.count.load(Ordering::SeqCst)
    }
}

/// `answer` gets the number of the request, from 0. A failed assertion in it also hangs up.
pub fn serve(answer: impl Fn(usize, &Request) -> Reply + Send + 'static) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let counter = count.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = || {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                line.trim_end().to_string()
            };
            let path = line().split(' ').nth(1).unwrap_or("").to_string();
            let headers: Vec<(String, String)> = std::iter::from_fn(|| {
                line().split_once(": ").map(|(n, v)| (n.to_lowercase(), v.to_string()))
            }).collect();
            let mut request = Request { path, headers, data: vec![], body: String::new() };
            request.data.resize(request.header("content-length").parse().unwrap_or(0), 0);
            reader.read_exact(&mut request.data).unwrap();
            request.body = String::from_utf8_lossy(&request.data).into_owned();
            if let Some(reply) = answer(counter.fetch_add(1, Ordering::SeqCst), &request).0 {
                stream.write_all(reply.as_bytes()).unwrap();
            }
        }
    });
    Server { url, count }
}

/// An empty folder of our own.
pub fn folder(name: &str) -> PathBuf {
    let id = format!("ace-upload-{name}-{}-{:?}", std::process::id(), std::thread::current().id());
    let folder = std::env::temp_dir().join(id);
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder
}
