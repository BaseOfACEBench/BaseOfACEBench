//! Uploading, as YouTube's guide to resumable uploads describes:
//! https://developers.google.com/youtube/v3/guides/using_resumable_upload_protocol

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use reqwest::{blocking::{Client, Response}, header::{CONTENT_RANGE, CONTENT_TYPE, LOCATION, RANGE}};
use serde_json::{Value, json};

use crate::{problem, text::Sidecar};

pub const ENDPOINT: &str = "https://www.googleapis.com/upload/youtube/v3/videos";
const GAMING: &str = "20";
/// Must be a multiple of 256 KiB.
const CHUNK: u64 = 32 << 20;
const MAX_FAILURES: u32 = 8;

pub fn request_body(title: &str, description: &str, video: &Sidecar, privacy: &str) -> Value {
    json!({
        "snippet": {
            "title": title, "description": description, "categoryId": GAMING, "defaultLanguage": "en",
            "tags": ["arbitrary code execution", "ACE", "TAS", "AI", video.title],
        },
        // Always explicit: YouTube publishes videos that don't set privacyStatus.
        "status": {"privacyStatus": privacy, "selfDeclaredMadeForKids": false},
    })
}

pub struct Upload<'a> {
    pub client: &'a Client,
    pub endpoint: &'a str,
    pub token: &'a str,
    pub chunk: u64,
    /// How long to wait after the first failure. Each further one doubles it.
    pub pause: Duration,
}

/// How far an upload is.
enum Progress {
    Done(Value),
    /// YouTube has this many bytes.
    Has(u64),
    /// Worth another try.
    Failed(String),
}

impl<'a> Upload<'a> {
    pub fn new(client: &'a Client, token: &'a str) -> Self {
        Self { client, endpoint: ENDPOINT, token, chunk: CHUNK, pause: Duration::from_secs(1) }
    }

    /// Upload a video. Returns what YouTube says about it.
    pub fn run(&self, path: &Path, body: &Value, progress: impl Fn(u64)) -> Result<Value> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let session = self.start(body, size)?;
        let (mut at, mut failures) = (0, 0);
        loop {
            let mut data = vec![];
            file.seek(SeekFrom::Start(at))?;
            (&file).take(self.chunk).read_to_end(&mut data)?;
            ensure!(!data.is_empty(), "the video changed during the upload");
            let range = format!("bytes {at}-{}/{size}", at + data.len() as u64 - 1);
            let mut step = self.put(&session, range, data)?;
            if let Progress::Failed(reason) = &step {
                failures += 1;
                ensure!(failures <= MAX_FAILURES, "the upload failed: {reason}");
                std::thread::sleep(self.pause * 2u32.pow(failures - 1));
                // It may have received some or all of it, so ask before sending more.
                step = self.put(&session, format!("bytes */{size}"), vec![])?;
            }
            match step {
                Progress::Done(video) => return Ok(video),
                Progress::Has(count) => {
                    ensure!(count < size, "YouTube has the whole video, but did not accept it");
                    if count > at {
                        failures = 0;
                    } else {
                        failures += 1;
                        ensure!(failures <= MAX_FAILURES, "the upload makes no progress");
                    }
                    at = count;
                    progress(100 * at / size);
                }
                Progress::Failed(_) => {} // Send the same part again.
            }
        }
    }

    /// Returns the address to send the video to. Anyone who has it can use it, so don't print it.
    fn start(&self, body: &Value, size: u64) -> Result<String> {
        let notify = body["status"]["privacyStatus"] == "public";
        for failure in 0.. {
            let reply = self.client.post(self.endpoint)
                .query(&[("uploadType", "resumable"), ("part", "snippet,status"), ("notifySubscribers", if notify { "true" } else { "false" })])
                .bearer_auth(self.token).header("X-Upload-Content-Length", size).header("X-Upload-Content-Type", "video/mp4")
                .json(body).send();
            let reason = match reply {
                Ok(reply) if reply.status().is_success() => {
                    let address = reply.headers().get(LOCATION).context("YouTube gave no address for the upload")?;
                    return Ok(address.to_str()?.into());
                }
                Ok(reply) if !reply.status().is_server_error() => bail!("YouTube refused the upload: {}", explain(reply)),
                Ok(reply) => reply.status().to_string(),
                Err(e) => problem(&e),
            };
            ensure!(failure < MAX_FAILURES, "could not start the upload: {reason}");
            std::thread::sleep(self.pause * 2u32.pow(failure));
        }
        unreachable!("the loop only ends by returning")
    }

    fn put(&self, session: &str, range: String, data: Vec<u8>) -> Result<Progress> {
        let reply = self.client.put(session).bearer_auth(self.token).header(CONTENT_TYPE, "video/mp4")
            .header(CONTENT_RANGE, range).body(data).send();
        let reply = match reply {
            Ok(reply) => reply,
            Err(e) => return Ok(Progress::Failed(problem(&e))),
        };
        Ok(match reply.status().as_u16() {
            200 | 201 => match reply.json() {
                Ok(video) => Progress::Done(video),
                Err(e) => Progress::Failed(problem(&e)),
            },
            // No range means that it has nothing yet.
            308 => Progress::Has(match reply.headers().get(RANGE) {
                None => 0,
                Some(range) => range.to_str()?.rsplit('-').next().and_then(|n| n.parse::<u64>().ok())
                    .ok_or_else(|| anyhow!("YouTube gave an unknown range"))? + 1,
            }),
            500..=599 => Progress::Failed(reply.status().to_string()),
            _ => bail!("YouTube refused the upload: {}", explain(reply)),
        })
    }
}

pub fn explain(reply: Response) -> String {
    let status = reply.status();
    let body: Value = reply.json().unwrap_or_default();
    format!("{status} {}", body["error"]["message"].as_str().unwrap_or(""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{client, pretend::{Reply, folder, serve}, text::tests::video};

    const SIZE: usize = 1000;

    fn upload(client: &Client, url: &str) -> Result<Value> {
        let path = folder("upload").join("video.mp4");
        std::fs::write(&path, movie())?;
        let upload = Upload { client, endpoint: url, token: "t0ken", chunk: 400, pause: Duration::from_millis(1) };
        upload.run(&path, &request_body("Title", "Text", &video(), "private"), |_| ())
    }

    fn movie() -> Vec<u8> {
        (0..SIZE).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn continues_after_interruptions() {
        let google = serve(move |n, request| {
            assert_eq!(request.header("authorization"), "Bearer t0ken");
            let range = request.header("content-range");
            let sent = |from: usize, to: usize| assert!(request.data == movie()[from..to], "wrong part for {range}");
            let has = |count: usize| Reply::new(308).with("Range", &format!("bytes=0-{}", count - 1));
            match n {
                0 => {
                    let body: Value = serde_json::from_str(&request.body).unwrap();
                    assert_eq!(body["status"], json!({"privacyStatus": "private", "selfDeclaredMadeForKids": false}));
                    assert!(request.path.contains("uploadType=resumable") && request.path.contains("notifySubscribers=false"));
                    assert_eq!(request.header("x-upload-content-length"), "1000");
                    Reply::new(200).with("Location", &format!("http://{}/session", request.header("host")))
                }
                1 => {
                    assert_eq!((range, &request.path[..]), ("bytes 0-399/1000", "/session"));
                    sent(0, 400);
                    has(300) // It didn't keep all of it.
                }
                2 => {
                    assert_eq!(range, "bytes 300-699/1000");
                    sent(300, 700);
                    Reply::new(503)
                }
                3 => {
                    assert_eq!((range, request.data.len()), ("bytes */1000", 0));
                    has(500)
                }
                4 => {
                    assert_eq!(range, "bytes 500-899/1000");
                    has(900)
                }
                5 => {
                    assert_eq!(range, "bytes 900-999/1000");
                    sent(900, 1000);
                    Reply::hang_up() // The answer got lost.
                }
                _ => {
                    assert_eq!(range, "bytes */1000", "sent the end twice, which could make a second video");
                    Reply::json(200, json!({"id": "abc", "status": {"privacyStatus": "private"}}))
                }
            }
        });
        assert_eq!(upload(&client().unwrap(), &google.url).unwrap()["id"], "abc");
        assert_eq!(google.count(), 7);
    }

    #[test]
    fn gives_up_on_refusals_and_long_failures() {
        let google = serve(|_, _| Reply::json(403, json!({"error": {"message": "quota exceeded"}})));
        let error = upload(&client().unwrap(), &google.url).unwrap_err().to_string();
        assert!(error.contains("quota exceeded"), "{error}");
        assert_eq!(google.count(), 1);

        let google = serve(|n, request| match n {
            0 => Reply::new(200).with("Location", &format!("http://{}/s3cret", request.header("host"))),
            _ => Reply::hang_up(),
        });
        let error = upload(&client().unwrap(), &google.url).unwrap_err();
        assert!(!format!("{error:#}{error:?}").contains("s3cret"), "{error:?}");
    }
}
