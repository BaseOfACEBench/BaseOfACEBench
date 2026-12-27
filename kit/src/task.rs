//! A task, and the definition of a run: everything that decides what a movie does.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::{bk2::{Bios, Console}, emulator::Emulator, payloads, systems::{self, System}};

const BIZHAWK_VERSION: &str = "2.11.1"; // Must match nix/bizhawk.nix.

pub fn sha1(data: &[u8]) -> String {
    format!("{:x}", Sha1::digest(data))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    id: String,
    /// The game's name, for videos.
    #[serde(default)]
    title: String,
    system: String,
    core: String,
    console: String,
    rom: FileSpec,
    bios: Option<BiosSpec>,
    /// Start the DS through its firmware.
    #[serde(default)]
    boot_firmware: bool,
    payload_size: Option<usize>,
    /// Why it is under the console's standard size.
    payload_size_reason: Option<String>,
    result_addr: String,
    max_frames: usize,
    /// Seconds, per payload.
    #[serde(default = "ten_minutes")]
    solve_timeout: u64,
}

/// Name, region and revision are the task author's, from No-Intro.
#[derive(Deserialize)]
struct FileSpec {
    file: String,
    sha1: String,
    name: Option<String>,
    region: Option<String>,
    revision: Option<String>,
}

/// The DS has three files, in the order of `Console::bios_files`.
#[derive(Deserialize)]
#[serde(untagged)]
enum BiosSpec {
    One(FileSpec),
    Several(Vec<FileSpec>),
}

impl Spec {
    fn bios(&self) -> &[FileSpec] {
        match &self.bios {
            None => &[],
            Some(BiosSpec::One(file)) => std::slice::from_ref(file),
            Some(BiosSpec::Several(files)) => files,
        }
    }
}

fn ten_minutes() -> u64 {
    600
}

/// "0xD000" or "D000".
pub fn parse_hex(text: &str) -> Option<i64> {
    let text = text.trim();
    let digits = text.strip_prefix("0x").or(text.strip_prefix("0X")).unwrap_or(text);
    (!digits.starts_with(['+', '-'])).then(|| i64::from_str_radix(digits, 16).ok()).flatten()
}

pub struct Task {
    pub id: String,
    pub title: String,
    pub system: &'static System,
    pub console: &'static Console,
    pub rom: Vec<u8>,
    /// All its files, one after the other.
    pub bios: Option<Vec<u8>>,
    pub boot_firmware: bool,
    pub rom_file: String,
    pub rom_name: Option<String>,
    pub region: Option<String>,
    pub revision: Option<String>,
    pub payload_size: usize,
    pub payload_size_reason: Option<String>,
    pub result_addr: u32,
    pub max_frames: usize,
    pub solve_timeout: u64,
    pub directory: PathBuf,
}

fn read_spec(directory: &Path) -> Result<(Spec, &'static System, &'static Console)> {
    let path = directory.join("task.json");
    let text = std::fs::read(&path).with_context(|| path.display().to_string())?;
    let spec: Spec = serde_json::from_slice(&text).with_context(|| path.display().to_string())?;
    let found = System::get(&spec.system).zip(Console::get(&spec.console))
        .filter(|(system, console)| system.consoles.contains(&console.name) && spec.core == console.core);
    let (system, console) = found.context("unsupported combination of system, core and console")?;
    match (console.bios.len(), spec.bios.is_some()) {
        (0, true) => bail!("{} tasks have no bios", console.name),
        (n, true) => ensure!(spec.bios().len() == n, "{} tasks with a bios need {n} of its files", console.name),
        (_, false) => ensure!(!console.needs_bios, "{} tasks need bios", console.name),
    }
    ensure!(!spec.boot_firmware || (console.name == "NTR" && spec.bios.is_some()), "boot_firmware needs the DS and its bios");
    for (name, files) in [("rom", std::slice::from_ref(&spec.rom)), ("bios", spec.bios())] {
        ensure!(files.iter().all(|f| !f.file.contains('/')), "{name} must be a file name, not a path");
    }
    let (size, standard) = (spec.payload_size.unwrap_or(system.payload_size), system.payload_size);
    ensure!(size <= standard, "payload_size can't be over the standard {standard}");
    ensure!(size == standard || spec.payload_size_reason.as_ref().is_some_and(|r| !r.is_empty()),
        "a payload_size under the standard {standard} needs a payload_size_reason");
    (system.payload)(size, 0, 0, &mut payloads::System)?;
    Ok((spec, system, console))
}

fn read_checked(name: &str, path: &Path, spec: &FileSpec) -> Result<Vec<u8>> {
    let data = std::fs::read(path).with_context(|| path.display().to_string())?;
    let hash = sha1(&data);
    ensure!(hash == spec.sha1.to_lowercase(), "wrong {name}: SHA-1 is {hash}, but the task needs {}", spec.sha1);
    Ok(data)
}

impl Task {
    /// Load a complete task directory, checking the ROM and BIOS against task.json.
    pub fn load(directory: &Path) -> Result<Self> {
        let (spec, system, console) = read_spec(directory)?;
        let bios: Vec<Vec<u8>> = spec.bios().iter()
            .map(|f| read_checked(&f.file, &directory.join(&f.file), f)).collect::<Result<_>>()?;
        let bios = (!bios.is_empty()).then(|| bios.concat());
        if let Some(bios) = &bios {
            console.check_bios(Bios { files: bios, boot_firmware: spec.boot_firmware })?;
        }
        Ok(Self {
            rom: read_checked("rom", &directory.join(&spec.rom.file), &spec.rom)?,
            bios, boot_firmware: spec.boot_firmware,
            result_addr: parse_hex(&spec.result_addr).and_then(|a| a.try_into().ok())
                .ok_or_else(|| anyhow!("unusable result_addr"))?,
            payload_size: spec.payload_size.unwrap_or(system.payload_size),
            payload_size_reason: spec.payload_size_reason,
            id: spec.id, title: spec.title, system, console,
            rom_file: spec.rom.file, rom_name: spec.rom.name, region: spec.rom.region, revision: spec.rom.revision,
            max_frames: spec.max_frames, solve_timeout: spec.solve_timeout,
            directory: directory.into(),
        })
    }

    pub fn bios(&self) -> Option<Bios<'_>> {
        self.bios.as_deref().map(|files| Bios { files, boot_firmware: self.boot_firmware })
    }

    pub fn open(&self) -> Result<Box<dyn Emulator>> {
        systems::open(self.console.name, &self.rom, self.bios())
    }

    /// What videos call the console. The Game Boy Color is a system of its own there.
    pub fn platform(&self) -> &'static str {
        if self.console.name == "CGB_E" { "gbc" } else { self.system.name }
    }

    /// What defines a run on this task, apart from the movie and payload.
    pub fn definition(&self) -> Value {
        json!({
            "task": self.id,
            "emulator": format!("BizHawk {BIZHAWK_VERSION}"),
            "core": self.console.core,
            "console": self.console.name,
            "sync_settings": self.console.sync(self.bios()),
            "rom_name": self.rom_name,
            "region": self.region,
            "revision": self.revision,
            "rom_sha1": sha1(&self.rom),
            // Without one, BizHawk uses the open replacement built into it.
            "bios_sha1": self.bios.as_deref().and_then(|b| self.console.bios_files(b).ok())
                .map(|files| files.into_iter().map(sha1).collect::<Vec<_>>().join(", ")),
            "start": "power-on, blank save data",
            "payload_size": self.payload_size,
            "standard_payload_size": self.system.payload_size,
            "payload_size_reason": self.payload_size_reason,
        })
    }
}

/// Combine a task definition with the ROM and BIOS you supply.
pub fn prepare(definition: &Path, output: &Path, rom: &Path, bios: &[PathBuf]) -> Result<()> {
    let (spec, ..) = read_spec(definition)?;
    match spec.bios().len() {
        0 => ensure!(bios.is_empty(), "this task does not take --bios"),
        1 => ensure!(bios.len() == 1, "this task needs --bios"),
        n => ensure!(bios.len() == n, "this task needs --bios {n} times, in the order of task.json"),
    }
    let mut files = vec![(&spec.rom.file, read_checked("rom", rom, &spec.rom)?)];
    for (spec, path) in spec.bios().iter().zip(bios) {
        files.push((&spec.file, read_checked(&spec.file, path, spec)?));
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(output).with_context(|| output.display().to_string())?;
    for (name, data) in files {
        std::fs::write(output.join(name), data)?;
    }
    std::fs::write(output.join("task.json"), std::fs::read(definition.join("task.json"))?)?;
    Ok(())
}
