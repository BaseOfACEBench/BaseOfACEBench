//! Decide whether a submission achieves ACE, using hidden payloads.

use std::{
    fs,
    io::Write,
    path::Path,
    process::{Command, Stdio},
};

use anyhow::{Context, Result, ensure};
use serde_json::{Map, Value, json};

use crate::{
    bk2::read_movie,
    emulator::Emulator,
    fork, libretro,
    payloads::{self, RESULT_LEN},
    submission::{Invalid, Submission, invalid},
    task::{Task, sha1},
};

pub const SETTLE_FRAMES: usize = 120;
/// Not real time, so that a busy computer gives the same report.
const CROSS_CHECK_CPU_SECONDS: u64 = 600;

/// A payload and the inputs that should deliver it.
pub struct Trial<'a> {
    pub code: &'a [u8],
    pub expected: &'a [u8],
    pub inputs: &'a [u64],
}

fn check_placement(addr: i64, size: usize, task: &Task) -> Result<u32> {
    let (end, result) = (addr.saturating_add(size as i64), i64::from(task.result_addr));
    if !task.system.ram.iter().any(|&(start, stop)| start <= addr && end <= stop) {
        return Err(invalid("payload must be loaded entirely in writable memory"));
    }
    if addr % task.system.align != 0 {
        return Err(invalid(format!("payload_addr must be a multiple of {}", task.system.align)));
    }
    if addr < result + RESULT_LEN as i64 && result < end {
        return Err(invalid("payload overlaps the result area"));
    }
    Ok(addr as u32)
}

/// How many frames at the start are the same in every movie.
pub(crate) fn shared_frames(movies: &[&[u64]]) -> usize {
    match movies {
        [first, rest @ ..] if !rest.is_empty() => (0..first.len())
            .take_while(|&i| rest.iter().all(|m| m.get(i) == Some(&first[i]))).count(),
        _ => 0,
    }
}

fn finish(task: &Task, console: &mut dyn Emulator, addr: u32, trial: &Trial, shared: usize) -> Value {
    console.watch_payload(addr, trial.code);
    let mut entered_at = None;
    for &mask in trial.inputs[shared..].iter().chain(&[0; SETTLE_FRAMES]) {
        console.frame(mask);
        if entered_at.is_none() && console.seen().entered {
            entered_at = Some(console.nanoseconds() as f64 / 1e9);
        }
    }
    let mut result = [0; RESULT_LEN];
    console.read(task.result_addr, &mut result);
    json!({"payload_executed": entered_at.is_some(), "payload_seconds": entered_at,
           "result_correct": result == trial.expected})
}

/// Replay every movie, and say what happened.
///
/// Until the movies differ, the console can't know which payload it will get, so no payload can have
/// run. That part is replayed once, without following every instruction, which matters for movies
/// hours long.
pub fn replay(task: &Task, addr: u32, trials: &[Trial]) -> Result<Vec<Value>> {
    let Some(first) = trials.first() else { return Ok(vec![]) };
    let shared = shared_frames(&trials.iter().map(|t| t.inputs).collect::<Vec<_>>());
    let all = fork::start(|| {
        let mut console = task.open()?;
        console.play(&first.inputs[..shared]);
        console.before_fork()?;
        let copies = trials.iter().map(|trial| fork::start(|| {
            console.in_child()?;
            Ok(finish(task, &mut *console, addr, trial, shared))
        })).collect::<Result<Vec<_>>>()?;
        Ok(copies.into_iter().map(|c| c.wait().unwrap_or_else(|e| json!({"error": e.to_string()}))).collect())
    })?;
    match all.wait() {
        Ok(Value::Array(outcomes)) => Ok(outcomes),
        Ok(_) => unreachable!("the copy sends a list"),
        Err(e) => Ok(vec![json!({"error": e.to_string()}); trials.len()]),
    }
}

/// Whether Gambatte agrees, or None if it can't play this movie.
fn second_emulator(task: &Task, trial: &Trial) -> Option<bool> {
    let power = task.console.bit("power")?;
    let reset = task.console.bit("reset").unwrap_or(0);
    if !["gameboy", "nes", "snes"].contains(&task.system.name) || trial.inputs.iter().any(|mask| mask & (power | reset) != 0) {
        return None;
    }
    let work = || {
        // SAFETY: plain calls, in a process of its own. Cores log to stdout, which is for the report.
        unsafe {
            let limit = libc::rlimit { rlim_cur: CROSS_CHECK_CPU_SECONDS, rlim_max: CROSS_CHECK_CPU_SECONDS };
            ensure!(libc::setrlimit(libc::RLIMIT_CPU, &limit) == 0 && libc::dup2(2, 1) == 1, "could not prepare");
        }
        let inputs = trial.inputs.iter().copied().chain([0; SETTLE_FRAMES]);
        if task.system.name == "nes" {
            // Mesen is one frame behind after power-on. Its RAM starts the same, except for 4 bytes.
            let inputs = std::iter::once(0).chain(inputs);
            let ram = libretro::play(&std::env::var("ACEKIT_MESEN")?, &[("game.nes", &task.rom)], libretro::NES, libretro::SYSTEM_RAM,
                &[("mesen_ramstate", "All 1s")], inputs)?;
            let offset = task.result_addr as usize;
            return Ok(json!(ram.get(offset..offset + RESULT_LEN) == Some(trial.expected)));
        }
        if task.system.name == "snes" {
            let (memory, start) = match task.result_addr {
                0x7E_0000..0x80_0000 => (libretro::SYSTEM_RAM, 0x7E_0000),
                0x40_0000..0x44_0000 => (libretro::SAVE_RAM, 0x40_0000),
                _ => return Ok(json!(null)), // It can't show the SA-1's internal RAM.
            };
            let ram = libretro::play(&std::env::var("ACEKIT_MESEN_S")?, &[("game.sfc", &task.rom)], libretro::SNES, memory,
                &[("mesen-s_ramstate", "All 0s")], inputs)?;
            let offset = task.result_addr as usize - start;
            return Ok(json!(ram.get(offset..offset + RESULT_LEN) == Some(trial.expected)));
        }
        let (mode, file) = if task.console.name == "DMG_B" { ("GB", "gb_bios.bin") } else { ("GBC", "gbc_bios.bin") };
        // It has no replacement: without a BIOS, it starts at the game's first instruction.
        let files: Vec<(&str, &[u8])> =
            [("game.gb", &task.rom[..])].into_iter().chain(task.bios.as_deref().map(|bios| (file, bios))).collect();
        let options = [
            ("gambatte_gb_hwmode", mode),
            ("gambatte_gb_bootloader", if task.bios.is_some() { "enabled" } else { "disabled" }),
            ("gambatte_up_down_allowed", "enabled"),
        ];
        let ram = libretro::play(&std::env::var("ACEKIT_GAMBATTE")?, &files, libretro::GAME_BOY,
            libretro::SYSTEM_RAM, &options, inputs)?;
        let offset = (task.result_addr as usize).checked_sub(0xC000).context("the result is not in work RAM")?;
        Ok(json!(ram.get(offset..offset + RESULT_LEN) == Some(trial.expected)))
    };
    fork::start(work).ok()?.wait().ok()?.as_bool()
}

/// Whether a DS solve still works when the ARM9's caches can hold something else than memory, as on a
/// real console. None if it can't be told: the emulator that has caches must first agree without that.
fn works_with_caches(task: &Task, trial: &Trial) -> Option<bool> {
    let power = task.console.bit("power")?;
    if trial.inputs.iter().any(|mask| mask & power != 0) {
        return None;
    }
    let mut replay = vec![];
    for file in [&task.rom, task.bios.as_ref().unwrap_or(&vec![])] {
        replay.extend(u32::try_from(file.len()).ok()?.to_le_bytes());
        replay.extend_from_slice(file);
    }
    replay.extend(trial.inputs.iter().chain(&[0; SETTLE_FRAMES]).flat_map(|&mask| (mask as u32).to_le_bytes()));
    let start = |caches: &str| {
        let mut player = Command::new(std::env::var_os("ACEKIT_DS_CACHES")?)
            .args([caches, &task.result_addr.to_string(), &RESULT_LEN.to_string()])
            .args(task.boot_firmware.then_some("firmware"))
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
        // It reads everything before it starts. If it can't, its output says so.
        let _ = player.stdin.take()?.write_all(&replay);
        Some(player)
    };
    let (coherent, real) = (start("coherent"), start("real")); // Both at once.
    let expected = trial.expected.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let [coherent, real] = [coherent, real].map(|player| {
        let output = player?.wait_with_output().ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim() == expected)
    });
    if coherent? { real } else { None }
}

/// The bigger payload size that a solve says it takes, and what is wrong with it.
fn claimed(submission: &Submission, task: &Task) -> Option<Map<String, Value>> {
    let claim = if let Some(error) = &submission.max_payload_error {
        json!({"error": error})
    } else {
        let size = submission.max_payload_size.filter(|s| *s > task.payload_size)?;
        match check_placement(submission.payload_addr, size, task) {
            Ok(_) => json!({"size": size}),
            Err(e) => json!({"size": size, "error": e.to_string()}),
        }
    };
    claim.as_object().cloned()
}

/// Returns the report. `save` keeps the payloads and movies for rendering.
pub fn grade(task: &Task, path: &Path, save: Option<&Path>) -> Result<Value> {
    if let Some(folder) = save {
        ensure!(!folder.exists(), "{} already exists", folder.display());
    }
    judge(task, path, save).or_else(|e| match e.downcast::<Invalid>() {
        Ok(e) => Ok(json!({"run": task.definition(), "solved": false, "error": e.to_string()})),
        Err(e) => Err(e), // Not a verdict.
    })
}

fn judge(task: &Task, path: &Path, save: Option<&Path>) -> Result<Value> {
    let submission = Submission::load(path)?;
    let addr = check_placement(submission.payload_addr, task.payload_size, task)?;
    // Generated only now that the submission is loaded and can no longer change.
    let mut secret = payloads::trials(task.system.payload, task.payload_size, addr, task.result_addr)?;
    let required = secret.len();
    let mut claim = claimed(&submission, task);
    if let Some(claim) = claim.as_ref().filter(|c| !c.contains_key("error")) {
        let size = claim["size"].as_u64().unwrap_or(0) as usize;
        secret.push((task.system.payload)(size, addr, task.result_addr, &mut payloads::System)?);
    }
    let movies = submission.solve(&secret.iter().map(|p| &p.code[..]).collect::<Vec<_>>(), task)?;

    let inputs: Vec<Result<Vec<u64>, String>> = movies.iter().map(|movie| match movie {
        None => Err("solve did not produce a movie".into()),
        Some(movie) => read_movie(movie, &task.rom, task.console, task.max_frames, task.bios())
            .map_err(|e| e.to_string()),
    }).collect();
    let valid: Vec<Trial> = secret.iter().zip(&inputs).filter_map(|(payload, inputs)| {
        Some(Trial { code: &payload.code, expected: &payload.expected, inputs: inputs.as_ref().ok()? })
    }).collect();
    let mut outcomes = replay(task, addr, &valid)?.into_iter();
    let mut trials: Vec<Map<String, Value>> = vec![];
    for ((payload, movie), inputs) in secret.iter().zip(&movies).zip(&inputs) {
        let mut trial = Map::new();
        match inputs {
            Err(error) => {
                trial.insert("error".into(), json!(error));
            }
            Ok(inputs) => {
                trial.insert("payload_sha1".into(), json!(sha1(&payload.code)));
                trial.insert("movie_sha1".into(), json!(movie.as_deref().map(sha1)));
                trial.insert("frames".into(), json!(inputs.len()));
                let outcome = outcomes.next().context("a trial has no outcome")?;
                trial.extend(outcome.as_object().cloned().context("a trial has no outcome")?);
            }
        }
        trials.push(trial);
    }
    if trials.len() > required { // Reported, but not part of the verdict.
        claim.get_or_insert_default().extend(trials.pop().unwrap_or_default());
    }

    let is = |trial: &Map<String, Value>, key: &str| trial.get(key) == Some(&Value::Bool(true));
    let solved = trials.iter().all(|t| is(t, "payload_executed") && is(t, "result_correct"));
    let slowest = trials.iter().filter_map(|t| t.get("payload_seconds")?.as_f64()).fold(0.0, f64::max);
    let played: Vec<&[u64]> = inputs[..required].iter().filter_map(|i| i.as_deref().ok()).collect();
    let digits = if addr < 1 << 16 { 4 } else { 8 };
    let mut report = json!({
        "run": task.definition(),
        "payload_addr": format!("0x{addr:0digits$X}"),
        "graded_on": time::OffsetDateTime::now_utc().date().to_string(),
        "solved": solved,
        "trials": trials,
        // When the payload started, in emulated time since power-on. The slowest one counts.
        "payload_seconds": solved.then_some(slowest),
        // Inputs depend on the payload from here on.
        "payload_input_frame": shared_frames(&played),
        "max_payload": claim,
        "video": submission.video,
    });
    if let Some(error) = &submission.video_error {
        report["video_error"] = json!(error);
    }
    if solved {
        // Advisory: emulators differ in timing, so a mismatch means "review by hand".
        report["second_emulator_agrees"] = json!(second_emulator(task, &valid[0]));
        if task.system.name == "nds" {
            report["works_with_caches"] = json!(works_with_caches(task, &valid[0]));
        }
    }
    if let Some(folder) = save {
        fs::create_dir_all(folder)?;
        for (i, (payload, movie)) in secret.iter().zip(&movies).enumerate() {
            let name = if i < required { i.to_string() } else { "_max".into() };
            fs::write(folder.join(format!("payload{name}.bin")), &payload.code)?;
            if let Some(movie) = movie {
                fs::write(folder.join(format!("movie{name}.bk2")), movie)?;
            }
        }
        fs::write(folder.join("report.json"), serde_json::to_string_pretty(&report)?)?;
    }
    Ok(report)
}

/// Judge the movies that `grade` saved once more. Returns the outcome of each.
pub fn recheck(task: &Task, folder: &Path) -> Result<Vec<Value>> {
    let read = |name: String| fs::read(folder.join(&name)).context(name);
    let report: Value = serde_json::from_slice(&read("report.json".into())?)?;
    let addr = report["payload_addr"].as_str().and_then(crate::task::parse_hex).context("no payload address")? as u32;
    let mut saved = vec![];
    for i in 0..report["trials"].as_array().context("no trials")?.len() {
        let code = read(format!("payload{i}.bin"))?;
        let expected = (task.system.expect)(&code).context("not a payload of ours")?;
        let movie = read(format!("movie{i}.bk2"))?;
        let inputs = read_movie(&movie, &task.rom, task.console, task.max_frames, task.bios())?;
        saved.push((code, expected, inputs));
    }
    let trials: Vec<Trial> = saved.iter().map(|(code, expected, inputs)| Trial { code, expected, inputs }).collect();
    replay(task, addr, &trials)
}
