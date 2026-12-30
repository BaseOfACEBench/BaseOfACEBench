//! Annotated video of a movie, replayed on the reference emulator.
//!
//! Drawing is slower than emulating. So one process plays the movie once, writing the sound, and at
//! regular points forks a copy of itself that draws the next segment.

use std::{
    collections::VecDeque,
    fs::{self, File},
    io::{BufWriter, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};

use crate::{
    bk2::{ACE_START, PAYLOAD_ENTRY, Subtitle, read_movie, read_subtitles},
    emulator::{AUDIO_RATE, Emulator},
    fork,
    grade::{SETTLE_FRAMES, shared_frames},
    task::{Task, parse_hex},
};
use canvas::{Canvas, SCALE};
use overlay::{BG, GAME_WIDTH, Game, HEIGHT, Moment, Overlay, Payload, WIDTH, clock, mark};

mod canvas;
mod overlay;

const SECOND: u64 = 1_000_000_000;

pub struct Options {
    /// The first frame to show.
    pub start: usize,
    /// How many frames one process draws.
    pub segment: usize,
    /// What `grade --save` made for the same solve.
    pub results: Option<PathBuf>,
    pub by: Option<String>,
}

/// A movie, and what is known about it.
pub struct Source {
    movie: Vec<u8>,
    payload: Option<Payload>,
    /// The first frame that depends on the payload.
    payload_input: usize,
    /// The submission's video.json.
    info: Value,
    graded_on: Value,
    /// The solve that made this movie passed grading.
    solved: bool,
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).with_context(|| path.display().to_string())
}

impl Source {
    /// A movie file, with the payload it enters if you say so, or what `grade --save` made.
    pub fn load(path: &Path, payload: Option<(&Path, u32)>) -> Result<Self> {
        if !path.is_dir() {
            let payload = payload.map(|(file, addr)| Ok::<_, anyhow::Error>(Payload { code: read(file)?, addr, correct: None }))
                .transpose()?;
            return Ok(Self {
                movie: read(path)?, payload, payload_input: 0, info: Value::Null, graded_on: Value::Null, solved: false,
            });
        }
        let report: Value = serde_json::from_slice(&read(&path.join("report.json"))?)?;
        let addr = report["payload_addr"].as_str().and_then(parse_hex).context("the report has no payload address")?;
        Ok(Self {
            movie: read(&path.join("movie0.bk2"))?,
            payload: Some(Payload {
                code: read(&path.join("payload0.bin"))?, addr: addr as u32,
                correct: report["trials"][0]["result_correct"].as_bool(),
            }),
            payload_input: report["payload_input_frame"].as_u64().context("the report has no payload_input_frame")? as usize,
            info: report["video"].clone(), graded_on: report["graded_on"].clone(),
            solved: report["solved"] == Value::Bool(true),
        })
    }

    /// Add what grading found out about the solve that made this movie.
    fn attach(&mut self, task: &Task, inputs: &[u64], results: &Path) -> Result<()> {
        let graded = Self::load(results, None)?;
        let other = read_movie(&graded.movie, &task.rom, task.console, task.max_frames, task.bios())?;
        let shared = shared_frames(&[inputs, &other]);
        // The same solve gives the same inputs until the payload goes in.
        let (entry, _) = mark(&read_subtitles(&self.movie), PAYLOAD_ENTRY)
            .with_context(|| format!("--results needs a movie with a '{PAYLOAD_ENTRY}' subtitle"))?;
        ensure!(shared >= entry, "not a movie by the solve in {}: they differ from frame {shared}, but the payload \
            goes in from frame {entry}", results.display());
        self.payload_input = shared.min(graded.payload_input);
        (self.info, self.graded_on, self.solved) = (graded.info, graded.graded_on, graded.solved);
        Ok(())
    }
}

/// Follows one console: when the payload first ran, and which video frame is due.
struct Watch<'a> {
    console: Box<dyn Emulator>,
    payload: Option<&'a Payload>,
    watch_from: usize,
    entry: usize,
    /// The payload's memory when the payload starts to go in.
    before: Option<Vec<u8>>,
    began: u64,
    executed_at: Option<u64>,
}

impl Watch<'_> {
    fn memory(&mut self) -> Vec<u8> {
        let mut memory = vec![];
        if let Some(payload) = self.payload {
            memory.resize(payload.code.len(), 0);
            self.console.read(payload.addr, &mut memory);
        }
        memory
    }

    fn frame(&mut self, index: usize, mask: u64) {
        if let Some(payload) = self.payload.filter(|_| index == self.watch_from) {
            self.console.watch_payload(payload.addr, &payload.code);
        }
        if self.payload.is_some() && index == self.entry {
            self.before = Some(self.memory());
        }
        self.console.frame(mask);
        if self.executed_at.is_none() && self.console.seen().entered {
            self.executed_at = Some(self.console.nanoseconds());
        }
    }

    fn elapsed(&self) -> u64 {
        self.console.nanoseconds() - self.began
    }

    /// Emulated frames can run long or short (for example while the screen is off), so follow
    /// emulated time to stay in sync with the audio.
    fn due(&self) -> u64 {
        let (frames, seconds) = self.console.specs().fps;
        let unit = u128::from(seconds) * u128::from(SECOND);
        ((u128::from(self.elapsed()) * u128::from(frames) + unit / 2) / unit) as u64
    }
}

/// Everything that stays the same during a video.
struct Scene<'a> {
    game: Game<'a>,
    payload: Option<&'a Payload>,
    inputs: &'a [u64],
    subtitles: &'a [Subtitle],
}

/// Draw input frames first..last. Returns the number of video frames.
fn draw_segment(scene: &Scene, watch: &mut Watch, first: usize, last: usize, path: &Path) -> Result<u64> {
    let specs = watch.console.specs();
    let mut encoder = Command::new("ffmpeg")
        .args(["-loglevel", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24"])
        .args(["-s", &format!("{}x{}", WIDTH * SCALE, HEIGHT * SCALE)])
        .args(["-r", &format!("{}/{}", specs.fps.0, specs.fps.1), "-i", "-"])
        // The HD color standard, and labels that say so. Players and YouTube assume it.
        .args(["-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p"])
        .args(["-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv"])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-threads", "2"])
        .arg(path).stdin(Stdio::piped()).spawn().context("starting ffmpeg")?;
    let mut video = encoder.stdin.take().context("no way to send pictures to ffmpeg")?;
    let mut overlay = Overlay::new(&scene.game, scene.payload, scene.inputs, scene.subtitles, first)?;
    let mut canvas = Canvas::new(WIDTH, HEIGHT, BG);
    let begin = watch.due();
    let mut written = begin;
    for index in first..last {
        watch.frame(index, scene.inputs[index]);
        let memory = watch.memory();
        canvas.screen(watch.console.pixels(), specs.width, (GAME_WIDTH, HEIGHT));
        overlay.draw(&mut canvas, &Moment {
            index, nanoseconds: watch.console.nanoseconds(), executed_at: watch.executed_at, memory: &memory,
            before: watch.before.as_deref(),
        });
        let due = watch.due().max(written);
        for _ in written..due {
            video.write_all(&canvas.data).context("ffmpeg stopped")?;
        }
        written = due;
    }
    drop(video);
    ensure!(encoder.wait()?.success(), "ffmpeg failed");
    Ok(written - begin)
}

/// Make a video, and a .json file next to it for publishing. Returns a summary.
pub fn render(task: &Task, mut source: Source, output: &Path, options: &Options) -> Result<String> {
    let mut inputs = read_movie(&source.movie, &task.rom, task.console, task.max_frames, task.bios())?;
    if let Some(results) = &options.results {
        source.attach(task, &inputs, results)?;
    }
    inputs.extend([0; SETTLE_FRAMES]);
    let start = options.start;
    ensure!(start < inputs.len(), "--start must be below {}", inputs.len());
    ensure!(options.segment > 0, "--segment must be at least 1");
    ensure!(source.payload.as_ref().is_none_or(|p| !p.code.is_empty()), "the payload is empty");
    let subtitles = read_subtitles(&source.movie);
    let marks: Vec<(&str, usize)> = [("ace_start", ACE_START), ("payload_entry", PAYLOAD_ENTRY)].into_iter()
        .filter_map(|(name, message)| Some((name, mark(&subtitles, message)?.0))).collect();
    let scene = Scene {
        game: Game {
            title: if task.title.is_empty() { &task.id } else { &task.title }, system: task.platform(),
            region: task.region.as_deref(), revision: task.revision.as_deref(), buttons: task.console.buttons, disc: task.console.disc_shift(),
            by: options.by.as_deref(),
        },
        payload: source.payload.as_ref(), inputs: &inputs, subtitles: &subtitles,
    };
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get().saturating_sub(2)).clamp(1, 12);

    let folder = tempfile::Builder::new().prefix("ace-render-").tempdir()?;
    let mut console = task.open()?;
    console.play(&inputs[..start]);
    let mut watch = Watch {
        began: console.nanoseconds(), console, payload: scene.payload, before: None, executed_at: None,
        watch_from: start.max(source.payload_input),
        entry: start.max(mark(&subtitles, PAYLOAD_ENTRY).map_or(inputs.len(), |(first, _)| first)),
    };
    let mut at = Map::new(); // Mark name -> seconds into the video.
    let (mut segments, mut running, mut frames) = (vec![], VecDeque::<fork::Copy>::new(), 0);
    let count = |copy: fork::Copy| -> Result<u64> { copy.wait()?.as_u64().context("a segment has no length") };
    // A copy of this process ends without writing out what is still buffered here.
    let sound = folder.path().join("audio.pcm");
    let mut audio = BufWriter::new(File::create(&sound)?);
    for first in (start..inputs.len()).step_by(options.segment) {
        let last = first.saturating_add(options.segment).min(inputs.len());
        if running.len() == workers {
            frames += running.pop_front().map_or(Ok(0), count)?;
        }
        let path = folder.path().join(format!("{}.mp4", segments.len()));
        watch.console.before_fork()?;
        running.push_back(fork::start(|| {
            watch.console.in_child()?;
            Ok(json!(draw_segment(&scene, &mut watch, first, last, &path)?))
        })?);
        segments.push(path);
        for (index, &mask) in inputs.iter().enumerate().take(last).skip(first) {
            for (name, _) in marks.iter().filter(|(_, frame)| *frame == index) {
                at.insert(name.to_string(), json!(watch.elapsed() as f64 / 1e9));
            }
            watch.frame(index, mask);
            for sample in watch.console.audio() {
                audio.write_all(&sample.to_le_bytes())?;
            }
        }
    }
    audio.into_inner()?;
    for copy in running {
        frames += count(copy)?;
    }
    let (total, seconds) = (watch.console.nanoseconds(), watch.elapsed() as f64 / 1e9);
    ensure!(frames.abs_diff(watch.due()) <= 2 && frames >= (inputs.len() - start) as u64 / 2,
        "{frames} video frames for {seconds:.1} seconds");

    let list = folder.path().join("segments");
    fs::write(&list, segments.iter().map(|p| format!("file '{}'\n", p.display())).collect::<String>())?;
    let joined = Command::new("ffmpeg").args(["-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i"]).arg(&list)
        .args(["-f", "s16le", "-ar", &AUDIO_RATE.to_string(), "-ac", "2", "-i"]).arg(&sound)
        .args(["-c:v", "copy", "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart"]).arg(output)
        .status().context("starting ffmpeg")?;
    ensure!(joined.success(), "ffmpeg failed");

    let run = task.definition();
    let sidecar = json!({
        "task": task.id, "system": task.platform(), "title": scene.game.title,
        "emulator": format!("{} ({})", run["emulator"].as_str().unwrap_or(""), task.console.core),
        "rom_name": run["rom_name"], "region": run["region"], "revision": run["revision"],
        "rom_sha1": run["rom_sha1"], "bios_sha1": run["bios_sha1"],
        "ace_seconds": watch.executed_at.map(|at| at as f64 / 1e9),
        "result_correct": source.payload.as_ref().and_then(|p| p.correct),
        "start_frame": start, "seconds": seconds, "marks": at, "info": source.info, "by": options.by,
        "graded_on": source.graded_on, "solved": source.solved,
        "video_bytes": fs::metadata(output)?.len(),
    });
    fs::write(output.with_extension("json"), serde_json::to_string_pretty(&sidecar)?)?;
    let ran = match (scene.payload, watch.executed_at) {
        (None, _) => String::new(),
        (_, None) => ", payload never ran".into(),
        (_, Some(at)) => format!(", payload ran at {}", clock(at)),
    };
    Ok(format!("{}: {}{ran}", output.display(), clock(total)))
}
