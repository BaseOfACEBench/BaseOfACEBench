//! A task, and the definition of a run: everything that decides what a movie does.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};

use crate::{bk2::{Bios, Console}, disc, emulator::Emulator, payloads, systems::{self, System}};

const BIZHAWK_VERSION: &str = "2.11.1"; // Must match nix/bizhawk.nix.

pub fn sha1(data: &[u8]) -> String {
    format!("{:x}", Sha1::digest(data))
}

/// Without holding all of the file in memory, as discs are big.
fn sha1_file(path: &Path) -> Result<String> {
    let mut hash = Sha1::new();
    std::fs::File::open(path).and_then(|mut file| std::io::copy(&mut file, &mut hash)).with_context(|| path.display().to_string())?;
    Ok(format!("{:x}", hash.finalize()))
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
    /// The rest of a game that is made of several files, such as discs with a .cue file.
    #[serde(default)]
    files: Vec<FileSpec>,
}

/// The DS has three files, in the order of `Console::bios_files`.
#[derive(Deserialize)]
#[serde(untagged)]
enum BiosSpec {
    One(FileSpec),
    Several(Vec<FileSpec>),
}

impl Spec {
    /// All files of the game. The main one is first.
    fn game(&self) -> impl Iterator<Item = &FileSpec> {
        std::iter::once(&self.rom).chain(&self.rom.files)
    }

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
    /// The contents, or for discs with a .cue file, what `disc::list` made.
    pub rom: Vec<u8>,
    pub rom_sha1: String,
    /// Of the files in `rom.files`.
    pub more_sha1: Vec<String>,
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
    /// The names of the game's and BIOS's files in it.
    pub files: Vec<String>,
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
    let mut names: Vec<&str> = spec.game().chain(spec.bios()).map(|f| f.file.as_str()).collect();
    ensure!(names.iter().all(|n| !n.contains('/')), "rom and bios must be file names, not paths");
    names.sort_unstable();
    ensure!(names.windows(2).all(|n| n[0] != n[1]), "two files have the same name");
    ensure!(spec.bios().iter().all(|f| f.files.is_empty()), "bios can't have more files");
    ensure!(is_cue(&spec.rom) || spec.rom.files.is_empty(), "only a game with a .cue file can have more files");
    ensure!(!is_cue(&spec.rom) || console.discs().is_some(), "{} has no discs", console.name);
    let (size, standard) = (spec.payload_size.unwrap_or(system.payload_size), system.payload_size);
    ensure!(size <= standard, "payload_size can't be over the standard {standard}");
    ensure!(size == standard || spec.payload_size_reason.as_ref().is_some_and(|r| !r.is_empty()),
        "a payload_size under the standard {standard} needs a payload_size_reason");
    (system.payload)(size, 0, 0, &mut payloads::System)?;
    Ok((spec, system, console))
}

fn is_cue(file: &FileSpec) -> bool {
    file.file.to_lowercase().ends_with(".cue")
}

fn check(name: &str, hash: &str, spec: &FileSpec) -> Result<()> {
    ensure!(hash == spec.sha1.to_lowercase(), "wrong {name}: SHA-1 is {hash}, but the task needs {}", spec.sha1);
    Ok(())
}

/// Check the files of a game with discs, and that there are no others. There is one .cue file per disc.
fn read_discs(directory: &Path, spec: &Spec) -> Result<Vec<u8>> {
    let mut unused: Vec<PathBuf> = vec![];
    for file in spec.game() {
        check(&file.file, &sha1_file(&directory.join(&file.file))?, file)?;
        unused.push(directory.join(&file.file));
    }
    let cues: Vec<PathBuf> = spec.game().filter(|f| is_cue(f)).map(|f| directory.join(&f.file)).collect();
    unused.retain(|path| !cues.contains(path));
    for cue in &cues {
        for part in disc::parts(cue)? {
            let at = unused.iter().position(|path| *path == part)
                .with_context(|| format!("task.json must list {} once in rom.files", part.display()))?;
            unused.remove(at);
        }
    }
    ensure!(unused.is_empty(), "no .cue file uses {}", unused[0].display());
    disc::list(&cues)
}

fn read_checked(name: &str, path: &Path, spec: &FileSpec) -> Result<Vec<u8>> {
    let data = std::fs::read(path).with_context(|| path.display().to_string())?;
    check(name, &sha1(&data), spec)?;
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
            rom: if is_cue(&spec.rom) {
                read_discs(directory, &spec)?
            } else {
                read_checked("rom", &directory.join(&spec.rom.file), &spec.rom)?
            },
            files: spec.game().chain(spec.bios()).map(|f| f.file.clone()).collect(),
            rom_sha1: spec.rom.sha1.to_lowercase(),
            more_sha1: spec.rom.files.iter().map(|f| f.sha1.to_lowercase()).collect(),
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

    /// What videos call the console. Some that share a system are on their own there.
    pub fn platform(&self) -> &'static str {
        match self.console.name {
            "CGB_E" => "gbc",
            "GG_US" | "GG_JP" => "gg",
            "SCD_US" | "SCD_JP" | "SCD_EU" => "segacd",
            "WSC" => "wsc",
            "TG16" | "TG16_CD" => "tg16",
            "PCE_CD" => "pcecd",
            "SGX" => "sgx",
            _ => self.system.name,
        }
    }

    /// Whether a payload can be here: entirely in one part of writable memory.
    pub fn has_ram(&self, start: i64, end: i64) -> bool {
        // The emulator gives the first WonderSwan the RAM of the Color.
        let missing = self.console.name == "WS" && start < 0x1_0000 && end > 0x4000
            // Only the Sega CD has more than work RAM.
            || self.console.name == "MD1_US" && start < 0xFF_0000;
        !missing && self.system.ram.iter().any(|&(from, to)| from <= start && end <= to)
    }

    /// What defines a run on this task, apart from the movie and payload.
    pub fn definition(&self) -> Value {
        let mut definition = json!({
            "task": self.id,
            "emulator": format!("BizHawk {BIZHAWK_VERSION}"),
            "core": self.console.core,
            "console": self.console.name,
            "sync_settings": self.console.sync(self.bios()),
            "rom_name": self.rom_name,
            "region": self.region,
            "revision": self.revision,
            "rom_sha1": self.rom_sha1,
            // Without one, BizHawk uses the open replacement built into it.
            "bios_sha1": self.bios.as_deref().and_then(|b| self.console.bios_files(b).ok())
                .map(|files| files.into_iter().map(sha1).collect::<Vec<_>>().join(", ")),
            "start": "power-on, blank save data",
            "payload_size": self.payload_size,
            "standard_payload_size": self.system.payload_size,
            "payload_size_reason": self.payload_size_reason,
        });
        if !self.more_sha1.is_empty() {
            definition["rom_files_sha1"] = json!(self.more_sha1);
        }
        definition
    }
}

/// Combine a task definition with the ROM and BIOS you supply. The files of a game that has several can be in
/// any order, and have any name.
pub fn prepare(definition: &Path, output: &Path, rom: &[PathBuf], bios: &[PathBuf]) -> Result<()> {
    let (spec, ..) = read_spec(definition)?;
    match spec.bios().len() {
        0 => ensure!(bios.is_empty(), "this task does not take --bios"),
        1 => ensure!(bios.len() == 1, "this task needs --bios"),
        n => ensure!(bios.len() == n, "this task needs --bios {n} times, in the order of task.json"),
    }
    let mut files: Vec<(&FileSpec, &Path)> = spec.bios().iter().zip(bios.iter().map(PathBuf::as_path)).collect();
    for (spec, path) in &files {
        check(&spec.file, &sha1_file(path)?, spec)?;
    }
    if let ([], [path]) = (&spec.rom.files[..], rom) {
        check("rom", &sha1_file(path)?, &spec.rom)?;
        files.push((&spec.rom, path));
    } else {
        let found: Vec<(String, &PathBuf)> = rom.iter().map(|path| Ok((sha1_file(path)?, path))).collect::<Result<_>>()?;
        for file in spec.game() {
            let (_, path) = found.iter().find(|(hash, _)| *hash == file.sha1.to_lowercase())
                .with_context(|| format!("none of the files with --rom is {}, with SHA-1 {}", file.file, file.sha1))?;
            files.push((file, path));
        }
    }
    if let Some(parent) = output.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::create_dir(output).with_context(|| output.display().to_string())?;
    for (file, path) in files {
        // Not with fs::copy, which also copies that a file is read-only.
        std::io::copy(&mut std::fs::File::open(path)?, &mut std::fs::File::create(output.join(&file.file))?)?;
    }
    std::fs::write(output.join("task.json"), std::fs::read(definition.join("task.json"))?)?;
    Ok(())
}
