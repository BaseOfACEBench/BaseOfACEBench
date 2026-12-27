//! Changing the title and description of a published video.

use anyhow::{Context, Result, anyhow, ensure};
use reqwest::blocking::{Client, Response};
use serde_json::{Value, json};

use crate::{problem, youtube::explain};

pub const ENDPOINT: &str = "https://www.googleapis.com/youtube/v3/videos";
/// What an update may set. YouTube clears some of these if they are left out, so send them all back.
const SETTABLE: [&str; 6] = ["title", "description", "tags", "categoryId", "defaultLanguage", "defaultAudioLanguage"];

/// The id in a link to a video.
pub fn video_id(url: &str) -> Option<&str> {
    let id = url.strip_prefix("https://youtu.be/").or_else(|| url.strip_prefix("https://www.youtube.com/watch?v="))?;
    let id = id.split(['?', '&', '#']).next()?;
    (id.len() == 11 && id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))).then_some(id)
}

/// The same snippet with another title and description.
pub fn with_text(old: &Value, title: &str, description: &str) -> Value {
    let mut new = json!({});
    for name in SETTABLE {
        if let Some(value) = old.get(name) {
            new[name] = value.clone();
        }
    }
    new["title"] = json!(title);
    new["description"] = json!(description);
    new
}

/// The lines that differ, with - or + in front. Nothing if the text is the same.
pub fn changes(old: &Value, new: &Value) -> Vec<String> {
    let lines = |snippet: &Value| -> Vec<String> {
        let part = |name: &str| snippet[name].as_str().unwrap_or("").trim_end().to_string();
        format!("{}\n{}", part("title"), part("description")).lines().map(String::from).collect()
    };
    let (old, new) = (lines(old), lines(new));
    // The longest common part of old[i..] and new[j..].
    let mut common = vec![vec![0; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i][j] = if old[i] == new[j] { common[i + 1][j + 1] + 1 } else { common[i + 1][j].max(common[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, vec![]);
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            (i, j) = (i + 1, j + 1);
        } else if j == new.len() || i < old.len() && common[i + 1][j] >= common[i][j + 1] {
            out.push(format!("- {}", old[i]));
            i += 1;
        } else {
            out.push(format!("+ {}", new[j]));
            j += 1;
        }
    }
    out
}

pub struct Editor<'a> {
    pub client: &'a Client,
    pub endpoint: &'a str,
    pub token: &'a str,
}

impl Editor<'_> {
    /// The video's snippet: its title, description, tags and so on.
    pub fn read(&self, id: &str) -> Result<Value> {
        let reply = self.client.get(self.endpoint).query(&[("part", "snippet"), ("id", id)]).bearer_auth(self.token).send();
        let reply = answer(reply, "show the video")?;
        reply.pointer("/items/0/snippet").cloned()
            .with_context(|| format!("YouTube has no video {id}, or this account can't see it"))
    }

    /// Only the snippet, so the privacy stays.
    pub fn write(&self, id: &str, snippet: &Value) -> Result<()> {
        let reply = self.client.put(self.endpoint).query(&[("part", "snippet")]).bearer_auth(self.token)
            .json(&json!({"id": id, "snippet": snippet})).send();
        answer(reply, "change the video").map(|_| ())
    }
}

fn answer(reply: reqwest::Result<Response>, what: &str) -> Result<Value> {
    let reply = reply.map_err(|e| anyhow!("could not {what}: {}", problem(&e)))?;
    ensure!(reply.status().is_success(), "YouTube refused to {what}: {}", explain(reply));
    reply.json().map_err(|e| anyhow!(problem(&e))).with_context(|| format!("could not {what}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{client, pretend::{Reply, serve}};

    #[test]
    fn finds_video_ids() {
        assert_eq!(video_id("https://youtu.be/dbClLyy2d24"), Some("dbClLyy2d24"));
        assert_eq!(video_id("https://www.youtube.com/watch?v=tXvS-_-xCRY&t=5"), Some("tXvS-_-xCRY"));
        for bad in ["https://youtu.be/", "https://example.com/dbClLyy2d24", "https://youtu.be/dbClLyy2d2/"] {
            assert_eq!(video_id(bad), None);
        }
    }

    #[test]
    fn shows_changed_lines() {
        let snippet = |title: &str, text: &str| json!({"title": title, "description": text});
        let old = snippet("[WR] Game", "One\n\nTwo\nThree");
        assert!(changes(&old, &snippet("[WR] Game", "One\n\nTwo\nThree\n")).is_empty());
        assert_eq!(changes(&old, &snippet("Game", "One\n\nTwo\nNew\nThree")), ["- [WR] Game", "+ Game", "+ New"]);
    }

    #[test]
    fn changes_only_the_text() {
        let google = serve(|n, request| {
            assert_eq!(request.header("authorization"), "Bearer t0ken");
            assert!(request.path.contains("part=snippet"));
            match n {
                0 => {
                    assert!(request.path.contains("id=abc"));
                    Reply::json(200, json!({"items": [{"id": "abc", "snippet": {"title": "Old", "description": "Old text",
                        "tags": ["TAS"], "categoryId": "20", "defaultLanguage": "en", "channelTitle": "Somebody"}}]}))
                }
                1 => {
                    let body: Value = serde_json::from_str(&request.body).unwrap();
                    assert_eq!(body, json!({"id": "abc", "snippet": {"title": "New", "description": "New text",
                        "tags": ["TAS"], "categoryId": "20", "defaultLanguage": "en"}}));
                    Reply::json(200, json!({}))
                }
                2 => Reply::json(200, json!({"items": []})),
                _ => Reply::json(403, json!({"error": {"message": "not yours"}})),
            }
        });
        let client = client().unwrap();
        let editor = Editor { client: &client, endpoint: &google.url, token: "t0ken" };
        let old = editor.read("abc").unwrap();
        let new = with_text(&old, "New", "New text");
        editor.write("abc", &new).unwrap();
        assert!(editor.read("abc").is_err());
        let error = editor.write("abc", &new).unwrap_err().to_string();
        assert!(error.contains("not yours"), "{error}");
    }
}
