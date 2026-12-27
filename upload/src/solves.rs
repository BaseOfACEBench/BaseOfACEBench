//! Finding a video's solve in the public solves repo.

use std::{collections::BTreeMap, io::Read};

use anyhow::{Result, anyhow, ensure};
use flate2::read::GzDecoder;
use serde_json::Value;

use crate::{problem, text::Sidecar};

pub const REPO: &str = "https://github.com/BaseOfACEBench/solves";

/// The repo as a .tar.gz. Without signing in, so that a private repo doesn't count.
pub fn download(client: &reqwest::blocking::Client) -> Result<Vec<u8>> {
    let reply = client.get(format!("{REPO}/archive/refs/heads/main.tar.gz")).send()
        .and_then(|r| r.error_for_status()).and_then(|r| r.bytes());
    Ok(reply.map_err(|e| anyhow!("could not read {REPO}: {}", problem(&e)))?.to_vec())
}

/// A solve in the repo, and what its solve.json says.
#[derive(Debug)]
pub struct Solve {
    pub folder: String,
    pub by: Option<String>,
    pub solved_on: Option<String>,
    pub video_url: Option<String>,
}

/// The video's solve.
pub fn find(archive: &[u8], video: &Sidecar) -> Result<Solve> {
    let mut files: BTreeMap<String, [Value; 2]> = BTreeMap::new();
    for entry in tar::Archive::new(GzDecoder::new(archive)).entries()? {
        let mut entry = entry?;
        let path = entry.path()?.to_string_lossy().into_owned();
        // <the archive's own folder>/<system>/<game>/<solve>/<file>
        let [_, system, game, solve, name] = path.split('/').collect::<Vec<_>>()[..] else { continue };
        let Some(kind) = ["solve.json", "task.json"].iter().position(|n| *n == name) else { continue };
        let mut data = vec![];
        entry.read_to_end(&mut data)?;
        files.entry(format!("{system}/{game}/{solve}")).or_default()[kind] = serde_json::from_slice(&data)?;
    }
    let mut found: Vec<Solve> = files.into_iter().filter(|(_, [solve, task])| {
        task["rom"]["sha1"].as_str().is_some_and(|s| s.eq_ignore_ascii_case(&video.rom_sha1))
            && video.ace_seconds.is_some() && solve["ace_seconds"].as_f64() == video.ace_seconds
    }).map(|(folder, [solve, _])| {
        let text = |name: &str| solve[name].as_str().filter(|t| !t.is_empty()).map(String::from);
        Solve { folder, by: text("by"), solved_on: text("solved_on"), video_url: text("video_url") }
    }).collect();
    ensure!(!found.is_empty(), "{REPO} has no solve with this video's ROM and time. Add it there and push it first");
    ensure!(found.len() == 1, "{REPO} has {} solves with this video's ROM and time: {}", found.len(),
        found.iter().map(|s| &s.folder[..]).collect::<Vec<_>>().join(", "));
    Ok(found.remove(0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::tests::video;
    use flate2::{Compression, write::GzEncoder};
    use serde_json::json;

    /// A solves repo as GitHub packs it. Each solve is (name, ROM SHA-1, time).
    fn archive(solves: &[(&str, &str, f64)]) -> Vec<u8> {
        let mut tar = tar::Builder::new(GzEncoder::new(vec![], Compression::fast()));
        let mut put = |name: String, value: Value| {
            let data = value.to_string();
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            tar.append_data(&mut header, format!("solves-main/{name}"), data.as_bytes()).unwrap();
        };
        put("README.md".into(), json!(""));
        for (name, rom, seconds) in solves {
            put(format!("gba/some-game/{name}/task.json"), json!({"rom": {"sha1": rom}}));
            put(format!("gba/some-game/{name}/solve.json"), json!({"ace_seconds": seconds, "by": "Me", "video_url": ""}));
            put(format!("gba/some-game/{name}/showoff/solve.json"), json!({"ace_seconds": seconds}));
        }
        tar.into_inner().unwrap().finish().unwrap()
    }

    #[test]
    fn needs_exactly_one_match() {
        let (video, other) = (video(), "ef".repeat(20));
        let (rom, time) = (&video.rom_sha1[..], video.ace_seconds.unwrap());
        let upper = rom.to_uppercase();
        let found = |solves: &[(&str, &str, f64)]| find(&archive(solves), &video);
        let right = found(&[("slower", rom, time + 1.0), ("right", &upper, time), ("other", &other, time)]).unwrap();
        assert_eq!((&right.folder[..], right.by.as_deref(), right.video_url), ("gba/some-game/right", Some("Me"), None));
        assert!(found(&[]).is_err());
        assert!(found(&[("slower", rom, time + 1.0), ("other", &other, time)]).is_err());
        assert!(found(&[("one", rom, time), ("two", rom, time)]).is_err());
    }
}
