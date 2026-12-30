//! Text that goes with a published video: title, description and chapters.

use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use time::{Date, macros::format_description};

// YouTube's limits. The title's is in characters, the description's in bytes.
const MAX_TITLE: usize = 100;
const MAX_DESCRIPTION: usize = 5000;
/// Starts the title of a world record.
pub const RECORD: &str = "[WR] ";
/// Seconds of warning before the glitch starts.
const LEAD: f64 = 30.0;
// YouTube ignores all chapters otherwise.
const MIN_CHAPTER: u64 = 10;
const MIN_CHAPTERS: usize = 3;

/// What `acekit render` writes next to a video.
#[derive(Clone, Deserialize)]
pub struct Sidecar {
    pub system: String,
    pub title: String,
    pub emulator: String,
    pub rom_name: Option<String>,
    pub region: Option<String>,
    pub revision: Option<String>,
    pub rom_sha1: String,
    pub bios_sha1: Option<String>,
    pub ace_seconds: Option<f64>,
    pub result_correct: Option<bool>,
    pub start_frame: u64,
    pub seconds: f64,
    pub marks: Marks,
    pub info: Option<Info>,
    pub graded_on: Option<String>,
    pub solved: bool,
    pub by: Option<String>,
    pub video_bytes: u64,
}

/// Seconds into the video.
#[derive(Clone, Default, Deserialize)]
pub struct Marks {
    pub ace_start: Option<f64>,
    pub payload_entry: Option<f64>,
}

/// The submission's video.json. The grader has checked it.
#[derive(Clone, Deserialize)]
pub struct Info {
    pub method: String,
    #[serde(default)]
    pub credits: Vec<String>,
}

fn clock(seconds: u64) -> String {
    let (hours, minutes) = (seconds / 3600, seconds / 60 % 60);
    let start = if hours > 0 { format!("{hours}:{minutes:02}") } else { minutes.to_string() };
    format!("{start}:{:02}", seconds % 60)
}

/// Nothing if the video is too short for YouTube to show any.
pub fn chapters(video: &Sidecar) -> Vec<(u64, String)> {
    let start = if video.start_frame == 0 { "Power-on" } else { "Start of clip" };
    let mut marks = vec![(0.0, start.to_string())];
    // A mark near the start has no room for its own chapter, and says little: it is a long setup.
    let ace = video.marks.ace_start.filter(|ace| ace - LEAD >= MIN_CHAPTER as f64);
    if let Some(ace) = ace {
        marks.push((ace - LEAD, format!("Glitch starts in {LEAD} seconds")));
    }
    // The time it runs counts from power-on, so in a clip only the mark of its entry is of use. A chapter
    // needs some video after it.
    let runs = if video.start_frame == 0 { video.ace_seconds } else { video.marks.payload_entry };
    if let Some(runs) = runs.map(|at| at.min(video.seconds - MIN_CHAPTER as f64)) {
        if ace.is_none() {
            marks.push((runs - LEAD, format!("Arbitrary code execution in {LEAD} seconds")));
        }
        marks.push((runs, "Arbitrary code execution".into()));
    }
    let mut kept: Vec<(u64, String)> = vec![];
    for (at, name) in marks {
        let at = at.max(0.0) as u64;
        let far = kept.last().is_none_or(|(last, _)| at >= last + MIN_CHAPTER);
        if far && video.seconds >= (at + MIN_CHAPTER) as f64 {
            kept.push((at, name));
        }
    }
    if kept.len() >= MIN_CHAPTERS { kept } else { vec![] }
}

/// What the options of the program say.
#[derive(Default)]
pub struct Options<'a> {
    pub by: Option<&'a str>,
    pub solved_on: Option<&'a str>,
    pub world_record: bool,
    pub solve_url: Option<&'a str>,
}

/// Returns the title and the description.
pub fn compose(video: &Sidecar, options: &Options) -> Result<(String, String)> {
    let ace = video.ace_seconds.filter(|_| video.solved && video.result_correct != Some(false))
        .context("this is not a video of a graded, successful solve")?;
    let platform = match &video.system[..] {
        "gameboy" => "Game Boy",
        "gba" => "GBA",
        "gbc" => "GBC",
        "genesis" => "Genesis",
        "gg" => "Game Gear",
        "n64" => "N64",
        "nds" => "DS",
        "nes" => "NES",
        "ngpc" => "NGPC",
        "pce" => "PC Engine",
        "pcecd" => "PC Engine CD",
        "psx" => "PS1",
        "saturn" => "Saturn",
        "segacd" => "Sega CD",
        "sgx" => "SuperGrafx",
        "sms" => "Master System",
        "snes" => "SNES",
        "tg16" => "TG-16",
        "wonderswan" => "WonderSwan",
        "wsc" => "WSC",
        other => bail!("unknown system {other}"),
    };
    let time = format!("{}.{:03}", clock(ace as u64), (ace * 1000.0) as u64 % 1000);
    let (region, revision) = (video.region.as_deref().unwrap_or(""), video.revision.as_deref().unwrap_or(""));
    let tags: Vec<&str> = [platform, region, revision].into_iter().filter(|t| !t.is_empty()).collect();
    let name = format!("{} ({})", video.title, tags.join(", "));
    let title = format!("{}{name} Any% / ACE TAS in {time}", if options.world_record { RECORD } else { "" });

    // The grading date is only right if this was not graded again later.
    let day = options.solved_on.or(video.graded_on.as_deref()).context("no date: use --solved-on")?;
    Date::parse(day, format_description!("[year]-[month]-[day]")).with_context(|| format!("{day:?} is not a date"))?;
    let by = options.by.or(video.by.as_deref()).unwrap_or("").trim();
    ensure!(!by.is_empty(), "who made the exploit? Use --by");

    let mut parts = vec![
        format!("{name}: arbitrary code execution {time} after power-on, using only controller input."),
        format!("Exploit by {by}.\nSolved on {day}."),
    ];
    if let Some(info) = &video.info {
        parts.push(format!("HOW IT WORKS\n{}", info.method));
        if !info.credits.is_empty() {
            parts.push(format!("CREDITS\n- {}", info.credits.join("\n- ")));
        }
    }
    if let Some(url) = options.solve_url {
        parts.push(format!("SOLVE\n{url}"));
    }
    let chapters: Vec<String> = chapters(video).iter().map(|(at, name)| format!("{} {name}", clock(*at))).collect();
    if !chapters.is_empty() {
        parts.push(format!("CHAPTERS\n{}", chapters.join("\n")));
    }
    let mut details = vec![
        format!("Tool-assisted, played back on {}. Not a real-time run by a person.", video.emulator),
        "Timed from power-on until the payload first runs.".into(),
    ];
    let facts = [("ROM", &video.rom_name), ("Region", &video.region), ("Revision", &video.revision),
        ("ROM SHA-1", &Some(video.rom_sha1.clone())), ("BIOS SHA-1", &video.bios_sha1)];
    details.extend(facts.into_iter().filter_map(|(name, value)| {
        Some(format!("{name}: {}", value.as_deref().filter(|v| !v.is_empty())?))
    }));
    parts.push(format!("DETAILS\n{}", details.join("\n")));
    let description = parts.join("\n\n");

    // Refuse rather than cut text off.
    for (name, text, size, limit) in [
        ("title", &title, title.chars().count(), MAX_TITLE),
        ("description", &description, description.len(), MAX_DESCRIPTION),
    ] {
        ensure!(size <= limit, "the {name} is {size} long; YouTube allows {limit}");
        ensure!(!text.contains(['<', '>']), "the {name} contains < or >, which YouTube rejects");
    }
    // Chapters are the only times that YouTube may find.
    let time = by.as_bytes().windows(4).any(|w| w[1] == b':' && [w[0], w[2], w[3]].iter().all(u8::is_ascii_digit));
    ensure!(!time, "who made the exploit contains a time such as 1:23, which would break the chapters");
    Ok((title, description))
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;

    pub fn video() -> Sidecar {
        serde_json::from_value(json!({
            "task": "gba/x", "system": "gba", "title": "Some Game", "emulator": "BizHawk 2.11.1 (mGBA)",
            "rom_name": "Some Game (USA)", "region": "USA", "revision": null, "rom_sha1": "ab".repeat(20),
            "bios_sha1": "cd".repeat(20), "ace_seconds": 9704.2019, "result_correct": true, "start_frame": 0,
            "seconds": 9750.0, "marks": {"ace_start": 7964.6, "payload_entry": 9677.4},
            "info": {"method": "It writes past a list.", "credits": ["Someone"]}, "graded_on": "2026-12-23",
            "solved": true, "by": "Someone Else", "video_bytes": 1,
        })).unwrap()
    }

    #[test]
    fn finds_chapters() {
        // The chapter comes 30 seconds before the ACE inputs.
        let expected = [(0, "Power-on"), (7934, "Glitch starts in 30 seconds"), (9704, "Arbitrary code execution")];
        assert_eq!(chapters(&video()), expected.map(|(at, name)| (at, name.to_string())));
        // This one sets up from power-on.
        let marks = Marks { ace_start: Some(2.5), payload_entry: Some(9677.4) };
        let expected = [(0, "Power-on"), (9674, "Arbitrary code execution in 30 seconds"), (9704, "Arbitrary code execution")];
        assert_eq!(chapters(&Sidecar { marks, ..video() }), expected.map(|(at, name)| (at, name.to_string())));
        // This one ends right after the payload runs.
        assert_eq!(chapters(&Sidecar { seconds: 9706.2, ..video() })[2].0, 9696);
        // In a clip, only the marks count from its start.
        let marks = Marks { ace_start: Some(100.0), payload_entry: Some(200.0) };
        let clip = Sidecar { marks, start_frame: 9000, seconds: 300.0, ..video() };
        assert_eq!(chapters(&clip).iter().map(|c| c.0).collect::<Vec<_>>(), [0, 70, 200]);
        // YouTube needs 3 chapters of 10 seconds or more, or it shows none.
        let marks = Marks { ace_start: Some(35.0), payload_entry: Some(36.0) };
        assert!(chapters(&Sidecar { marks, ace_seconds: Some(38.0), seconds: 60.0, ..video() }).is_empty());
    }

    #[test]
    fn writes_title_and_description() {
        let options = Options { by: Some("Claude Opus 5.6"), solve_url: Some("https://example.com/solve"), ..Default::default() };
        let (title, text) = compose(&video(), &options).unwrap();
        assert_eq!(title, "Some Game (GBA, USA) Any% / ACE TAS in 2:41:44.201");
        let expected = format!("Some Game (GBA, USA): arbitrary code execution 2:41:44.201 after power-on, using only \
            controller input.\n\nExploit by Claude Opus 5.6.\nSolved on 2026-12-23.\n\nHOW IT WORKS\nIt writes past a \
            list.\n\nCREDITS\n- Someone\n\nSOLVE\nhttps://example.com/solve\n\nCHAPTERS\n0:00 Power-on\n2:12:14 Glitch \
            starts in 30 seconds\n2:41:44 Arbitrary code execution\n\nDETAILS\nTool-assisted, played back on BizHawk 2.11.1 \
            (mGBA). Not a real-time run by a person.\nTimed from power-on until the payload first runs.\nROM: Some \
            Game (USA)\nRegion: USA\nROM SHA-1: {}\nBIOS SHA-1: {}", "ab".repeat(20), "cd".repeat(20));
        assert_eq!(text, expected);

        let with = |options: Options| compose(&video(), &options);
        assert_eq!(with(Options { world_record: true, ..Default::default() }).unwrap().0, format!("[WR] {title}"));
        assert!(with(Options { solved_on: Some("2026-12-22"), ..Default::default() }).unwrap().1.contains("Solved on 2026-12-22."));
        assert!(with(Options::default()).unwrap().1.contains("Exploit by Someone Else."));
        let revised = Sidecar { revision: Some("Rev 1".into()), ..video() };
        assert!(compose(&revised, &options).unwrap().0.starts_with("Some Game (GBA, USA, Rev 1) Any%"));
        // A show-off payload has no expected result.
        assert!(compose(&Sidecar { result_correct: None, ..video() }, &options).is_ok());

        assert!(with(Options { solved_on: Some("yesterday"), ..Default::default() }).is_err());
        assert!(with(Options { by: Some("x at 1:23"), ..Default::default() }).is_err());
        assert!(with(Options { by: Some("<b>"), ..Default::default() }).is_err());
        for bad in [
            Sidecar { result_correct: Some(false), ..video() }, Sidecar { solved: false, ..video() },
            Sidecar { ace_seconds: None, ..video() }, Sidecar { title: "x".repeat(100), ..video() },
            Sidecar { by: None, ..video() },
        ] {
            assert!(compose(&bad, &Options::default()).is_err());
        }
    }
}
