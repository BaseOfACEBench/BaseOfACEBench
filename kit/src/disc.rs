//! PlayStation discs, exactly as BizHawk hands them to its core. See BizHawk.Emulation.DiscSystem.
//!
//! A game is either the contents of one .bin file, which is a disc with one data track, or a list of
//! .cue files made by `list`, one per disc. A .cue file says which .bin files its disc is made of.

use std::{
    collections::HashMap,
    fs::File,
    os::unix::fs::FileExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
};

use anyhow::{Context, Result, bail, ensure};

use crate::bk2::crc32;

pub const SECTOR: usize = 2352;
/// With the subcode, which has the position on the disc.
pub const FULL_SECTOR: usize = SECTOR + 96;
/// Sectors before the first one of the first track.
const PREGAP: i32 = 150;
/// Sectors in a second.
const SECOND: i32 = 75;
const LONGEST: i32 = 100 * 60 * SECOND;
const SYNC: [u8; 12] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];
/// CD-ROM XA, which is what BizHawk calls every disc with a mode 2 track.
const SESSION_FORMAT: i32 = 0x20;
const DATA_TRACK: u8 = 4;
const LEAD_OUT: u8 = 0xAA;
/// What a list of .cue files starts with. A .bin file starts with SYNC.
const LIST: &[u8] = b"ACE discs\n";

/// What the core asks for as a table of contents.
#[repr(C)]
pub struct Toc {
    first: i32,
    last: i32,
    format: i32,
    tracks: [Track; 101],
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Track {
    adr: i32,
    control: i32,
    lba: i32,
    valid: i32,
}

enum Source {
    Memory(Arc<Vec<u8>>),
    File(File),
}

impl Source {
    fn len(&self) -> Result<u64> {
        Ok(match self {
            Source::Memory(data) => data.len() as u64,
            Source::File(file) => file.metadata()?.len(),
        })
    }
    fn read(&self, at: u64, out: &mut [u8]) -> std::io::Result<()> {
        match self {
            Source::Memory(data) => out.copy_from_slice(&data[at as usize..][..out.len()]),
            Source::File(file) => file.read_exact_at(out, at)?,
        }
        Ok(())
    }
}

/// Sectors in a row that differ only in their data and position.
#[derive(Clone, Copy)]
struct Run {
    /// Its first sector.
    lba: i32,
    /// A source, and where in it the first sector is. Without one, the sectors are empty.
    from: Option<(usize, u64)>,
    /// The first sector's position in the track.
    relative: i32,
    track: u8,
    index: u8,
    control: u8,
    /// Whether the subcode says that this is a gap.
    pause: bool,
}

pub struct Disc {
    sources: Vec<Source>,
    /// The last one is the lead-out, which never ends.
    runs: Vec<Run>,
    toc: [Track; 101],
    last_track: i32,
    /// Changes to the subcode, from an .sbi file.
    patches: HashMap<i32, [u8; 12]>,
}

/// A track as a .cue file has it.
struct Listed {
    file: usize,
    control: u8,
    pregap: i32,
    postgap: i32,
    /// (number, sector in the file)
    indexes: Vec<(u8, i32)>,
}

struct Cue {
    files: Vec<String>,
    tracks: Vec<Listed>,
}

/// "MM:SS:FF" as a number of sectors.
fn sectors(text: &str) -> Option<i32> {
    let bytes = text.as_bytes();
    let good = bytes.len() == 8 && bytes.iter().enumerate().all(|(i, b)| if i % 3 == 2 { *b == b':' } else { b.is_ascii_digit() });
    let part = |at: usize| text[at..at + 2].parse::<i32>().ok();
    good.then(|| Some((part(0)? * 60 + part(3)?) * SECOND + part(6)?))?
}

/// Read a .cue file. BizHawk guesses what a strange one means. This refuses it.
fn parse(text: &str) -> Result<Cue> {
    let mut cue = Cue { files: vec![], tracks: vec![] };
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (key, rest) = line.split_once([' ', '\t']).unwrap_or((line, ""));
        let rest = rest.trim();
        let strange = || format!("unusable line in a .cue file: {line:?}");
        let words: Vec<&str> = rest.split_whitespace().collect();
        match (key.to_ascii_uppercase().as_str(), &words[..]) {
            // For people, except that BizHawk looks for more sessions here.
            ("REM", [word, number, ..]) if word.eq_ignore_ascii_case("SESSION") => ensure!(["1", "01"].contains(number), strange()),
            ("REM" | "CATALOG" | "CDTEXTFILE" | "TITLE" | "PERFORMER" | "SONGWRITER" | "ISRC", _) => {}
            ("FILE", _) => {
                let name = rest.strip_suffix("BINARY").map(str::trim_end)
                    .and_then(|name| name.strip_prefix('"')?.strip_suffix('"')).with_context(strange)?;
                let plain = !name.is_empty() && !name.contains(['/', '\\', '"']);
                ensure!(plain && name.to_lowercase().ends_with(".bin"), strange());
                ensure!(cue.files.len() == cue.tracks.last().map_or(0, |t| t.file + 1), "a .cue file has a FILE without a TRACK");
                ensure!(!cue.files.iter().any(|f| f == name), "a .cue file has a FILE twice");
                cue.files.push(name.into());
            }
            ("TRACK", [number, kind]) => {
                let file = cue.files.len().checked_sub(1).with_context(strange)?;
                ensure!(number.parse() == Ok(cue.tracks.len() + 1) && cue.tracks.len() < 99, strange());
                let control = match *kind {
                    "AUDIO" => 0,
                    "MODE2/2352" => DATA_TRACK,
                    _ => bail!("only AUDIO and MODE2/2352 tracks work, not {kind}"),
                };
                cue.tracks.push(Listed { file, control, pregap: 0, postgap: 0, indexes: vec![] });
            }
            ("FLAGS" | "PREGAP" | "POSTGAP" | "INDEX", _) => {
                let track = cue.tracks.last_mut().with_context(strange)?;
                match (key.to_ascii_uppercase().as_str(), &words[..]) {
                    ("FLAGS", flags) => for flag in flags {
                        track.control |= match *flag {
                            "PRE" => 1,
                            "DCP" => 2,
                            "4CH" => 8,
                            _ => bail!(strange()),
                        };
                    },
                    ("PREGAP", [time]) if track.indexes.is_empty() => track.pregap = sectors(time).with_context(strange)?,
                    // BizHawk crashes when the game reads one after a data track.
                    ("POSTGAP", [time]) if track.control & DATA_TRACK == 0 => track.postgap = sectors(time).with_context(strange)?,
                    ("INDEX", [number, time]) => {
                        let (number, at) = (number.parse().ok().with_context(strange)?, sectors(time).with_context(strange)?);
                        let good = match track.indexes.last() {
                            None => number <= 1,
                            // Only index 0 can be empty.
                            Some(&(last, from)) => number == last + 1 && (at > from || last == 0 && at == from),
                        };
                        ensure!(good && number <= 99, strange());
                        track.indexes.push((number, at));
                    }
                    _ => bail!(strange()),
                }
            }
            _ => bail!(strange()),
        }
    }
    ensure!(cue.tracks.first().is_some_and(|t| t.control & DATA_TRACK != 0), "a PlayStation disc starts with a MODE2/2352 track");
    ensure!(cue.files.len() == cue.tracks[cue.tracks.len() - 1].file + 1, "a .cue file has a FILE without a TRACK");
    for (i, track) in cue.tracks.iter_mut().enumerate() {
        ensure!(track.indexes.iter().any(|(number, _)| *number == 1), "track {} has no INDEX 01", i + 1);
        ensure!(i > 0 || track.indexes[0] == (1, 0), "the first track must start at 00:00:00");
    }
    Ok(cue)
}

/// The changes that an .sbi file makes to the subcode: a sector, and 12 bytes or nothing for each.
fn parse_sbi(data: &[u8]) -> Result<Vec<(i32, [Option<u8>; 12])>> {
    let mut rest = data.strip_prefix(b"SBI\0").context("not an .sbi file")?;
    let mut found = vec![];
    while let [minute, second, frame, kind, more @ ..] = rest {
        ensure!([minute, second, frame].iter().all(|n| **n >> 4 < 10 && **n & 15 < 10), "broken .sbi file");
        let [minute, second, frame] = [minute, second, frame].map(|n| i32::from(n >> 4) * 10 + i32::from(n & 15));
        let place = match kind {
            1 => 0..10,
            2 => 3..6,
            3 => 7..10,
            _ => bail!("broken .sbi file"),
        };
        let (new, after) = more.split_at_checked(place.len()).context("broken .sbi file")?;
        let mut patch = [None; 12];
        patch[place].iter_mut().zip(new).for_each(|(to, from)| *to = Some(*from));
        found.push(((minute * 60 + second) * SECOND + frame - PREGAP, patch));
        rest = after;
    }
    ensure!(rest.is_empty(), "broken .sbi file");
    Ok(found)
}

/// A game that is made of these .cue files, one per disc.
pub fn list(cues: &[PathBuf]) -> Result<Vec<u8>> {
    let mut out = LIST.to_vec();
    for path in cues {
        let path = std::path::absolute(path)?;
        let name = path.to_str().filter(|p| !p.contains('\n')).context("unusable file name")?;
        out.extend(name.bytes().chain(*b"\n"));
    }
    Ok(out)
}

fn read_cue(path: &Path) -> Result<Cue> {
    let text = std::fs::read(path).with_context(|| path.display().to_string())?;
    parse(std::str::from_utf8(&text).context("not UTF-8")?).with_context(|| path.display().to_string())
}

/// BizHawk looks for this file next to the .cue file. It has the copy protection of some European games.
fn sbi(cue: &Path) -> PathBuf {
    cue.with_extension("sbi")
}

/// The other files that the disc of a .cue file is made of.
pub fn parts(cue: &Path) -> Result<Vec<PathBuf>> {
    let files = read_cue(cue)?.files.into_iter().map(|name| cue.with_file_name(name));
    Ok(files.chain(Some(sbi(cue)).filter(|sbi| sbi.exists())).collect())
}

/// The discs of a game.
pub fn open(rom: &[u8]) -> Result<Vec<Disc>> {
    let Some(list) = rom.strip_prefix(LIST) else {
        return Ok(vec![Disc::from_bin(rom)?]);
    };
    let paths: Vec<&Path> = std::str::from_utf8(list)?.lines().map(Path::new).collect();
    ensure!(!paths.is_empty(), "a game without discs");
    paths.into_iter().map(|path| Disc::from_cue(path).with_context(|| path.display().to_string())).collect()
}

/// One copy of a disc for all that use it, because discs are big.
fn shared(disc: &[u8]) -> Arc<Vec<u8>> {
    static LAST: Mutex<Weak<Vec<u8>>> = Mutex::new(Weak::new());
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(same) = last.upgrade().filter(|d| d.as_slice() == disc) {
        return same;
    }
    let new = Arc::new(disc.to_vec());
    *last = Arc::downgrade(&new);
    new
}

/// Minutes, seconds and frames, in binary-coded decimal.
fn time(sector: i32) -> [u8; 3] {
    let sector = sector.unsigned_abs();
    [sector / 75 / 60, sector / 75 % 60, sector % 75].map(|n| (n / 10 * 16 + n % 10) as u8)
}

/// The error detection code of CD-ROM sectors.
fn edc(data: &[u8]) -> u32 {
    data.iter().fold(0, |edc, &byte| {
        (0..8).fold(edc ^ u32::from(byte), |edc, _| edc >> 1 ^ if edc & 1 != 0 { 0xD801_8001 } else { 0 })
    })
}

fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0, |crc, &byte| {
        (0..8).fold(crc ^ u16::from(byte) << 8, |crc, _| crc << 1 ^ if crc & 0x8000 != 0 { 0x1021 } else { 0 })
    })
}

impl Disc {
    fn from_bin(data: &[u8]) -> Result<Self> {
        ensure!(data.starts_with(&SYNC) && data[15] == 2, "the disc does not start with a MODE2/2352 track");
        let cue = parse("FILE \"game.bin\" BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00")?;
        Self::new(cue, vec![Source::Memory(shared(data))])
    }

    fn from_cue(path: &Path) -> Result<Self> {
        let cue = read_cue(path)?;
        let open = |name: &String| {
            let file = path.with_file_name(name);
            Ok(Source::File(File::open(&file).with_context(|| file.display().to_string())?))
        };
        let sources = cue.files.iter().map(open).collect::<Result<_>>()?;
        let mut disc = Self::new(cue, sources)?;
        if sbi(path).exists() {
            disc.patch(&std::fs::read(sbi(path))?)?;
        }
        Ok(disc)
    }

    /// Lay out the tracks. The sectors before 0 are the first track's pregap.
    fn new(cue: Cue, sources: Vec<Source>) -> Result<Self> {
        let mut disc = Self { sources, runs: vec![], toc: [Track::default(); 101], last_track: cue.tracks.len() as i32, patches: HashMap::new() };
        let mut lba = -PREGAP;
        for (i, listed) in cue.tracks.iter().enumerate() {
            let track = i as u8 + 1;
            let size = disc.sources[listed.file].len()?;
            ensure!(size.is_multiple_of(SECTOR as u64) && size / (SECTOR as u64) < LONGEST as u64,
                "a .bin file doesn't have 2352 bytes per sector: {}", cue.files[listed.file]);
            let previous = i.checked_sub(1).map(|i| &cue.tracks[i]);
            let next = cue.tracks.get(i + 1).filter(|t| t.file == listed.file);
            let mut indexes = listed.indexes.clone();
            if indexes[0].0 == 1 {
                // The first track in a file has everything before index 1 as its pregap.
                let first = previous.is_none_or(|p| p.file != listed.file);
                indexes.insert(0, (0, if first { 0 } else { indexes[0].1 }));
            } else if previous.is_none_or(|p| p.file != listed.file) {
                ensure!(indexes[0].1 == 0, "track {track} must start at the start of its file");
            }
            let end = next.map_or((size / SECTOR as u64) as i32, |t| t.indexes[0].1);
            ensure!(end > indexes[indexes.len() - 1].1, "track {track} is empty, or its file is too short");
            indexes.push((0, end));

            ensure!(i > 0 || [0, PREGAP].contains(&listed.pregap), "the first track has a strange PREGAP");
            let pregap = if i == 0 { PREGAP } else { listed.pregap };
            let mut run = Run {
                lba, from: None, relative: indexes[0].1 - indexes[1].1 - pregap, track, index: 0, control: listed.control, pause: true,
            };
            let start = lba;
            disc.runs.push(run);
            lba += pregap;
            for pair in indexes.windows(2) {
                run = Run {
                    lba, from: Some((listed.file, pair[0].1 as u64 * SECTOR as u64)), relative: run.relative + lba - run.lba,
                    index: pair[0].0, pause: pair[0].0 == 0, ..run
                };
                if run.index == 1 {
                    disc.toc[track as usize] = Track { adr: 1, control: listed.control.into(), lba, valid: 1 };
                }
                disc.runs.push(run);
                lba += pair[1].1 - pair[0].1;
            }
            // When data follows audio, only the last two seconds of the gap belong to the data.
            if let Some(audio) = previous.filter(|p| p.control & DATA_TRACK == 0 && listed.control & DATA_TRACK != 0) {
                disc.split(disc.toc[track as usize].lba - PREGAP, start, audio.control);
            }
            disc.runs.push(Run { lba, from: None, relative: run.relative + lba - run.lba, pause: true, ..run });
            lba += listed.postgap;
            ensure!(lba < LONGEST, "the disc is too long");
        }
        let control = cue.tracks[cue.tracks.len() - 1].control;
        disc.runs.push(Run { lba, from: None, relative: 0, track: LEAD_OUT, index: 1, control, pause: true });
        disc.toc[100] = Track { adr: 1, control: 0, lba, valid: 1 };
        ensure!(lba >= 26, "the disc is too short");
        // Drop empty runs, such as gaps that aren't there.
        disc.runs = disc.runs.iter().zip(&disc.runs[1..]).filter(|(run, next)| run.lba < next.lba).map(|(run, _)| *run)
            .chain(disc.runs.last().copied()).collect();
        Ok(disc)
    }

    /// Give the sectors from `start` up to `end` another control field.
    fn split(&mut self, end: i32, start: i32, control: u8) {
        let mut runs = vec![];
        for (i, run) in self.runs.iter().enumerate() {
            let over = self.runs.get(i + 1).map_or(i32::MAX, |next| next.lba);
            let cut = end.clamp(run.lba, over);
            if run.lba < start || cut == run.lba || run.index != 0 {
                runs.push(*run);
                continue;
            }
            runs.push(Run { control, ..*run });
            let skipped = cut - run.lba;
            let from = run.from.map(|(source, at)| (source, at + skipped as u64 * SECTOR as u64));
            runs.push(Run { lba: cut, from, relative: run.relative + skipped, ..*run });
        }
        self.runs = runs;
    }

    fn patch(&mut self, data: &[u8]) -> Result<()> {
        for (lba, patch) in parse_sbi(data)? {
            ensure!((-PREGAP..self.toc[100].lba).contains(&lba), "an .sbi file for another disc");
            let mut q = self.patches.get(&lba).copied().unwrap_or_else(|| self.position(lba));
            q.iter_mut().zip(patch).for_each(|(to, from)| *to = from.unwrap_or(*to));
            // The checksum is wrong on purpose. That is the copy protection.
            let check = crc16(&q[..10]);
            q[10..].copy_from_slice(&check.to_be_bytes());
            self.patches.insert(lba, q);
        }
        Ok(())
    }

    pub fn toc(&self) -> Toc {
        Toc { first: 1, last: self.last_track, format: SESSION_FORMAT, tracks: self.toc }
    }

    fn run(&self, lba: i32) -> &Run {
        &self.runs[self.runs.partition_point(|run| run.lba <= lba).max(1) - 1]
    }

    /// Channel Q of a sector's subcode, which says where on the disc it is.
    fn position(&self, lba: i32) -> [u8; 12] {
        let run = self.run(lba);
        let decimal = |n: u8| if n == LEAD_OUT { n } else { n / 10 * 16 + n % 10 };
        let mut q = [run.control << 4 | 1, decimal(run.track), decimal(run.index), 0, 0, 0, 0, 0, 0, 0, 0, 0];
        q[3..6].copy_from_slice(&time(run.relative + lba - run.lba));
        // BizHawk doesn't add the pregap in the lead-out.
        q[7..10].copy_from_slice(&time(if run.track == LEAD_OUT { lba } else { lba + PREGAP }));
        let check = !crc16(&q[..10]);
        q[10..].copy_from_slice(&check.to_be_bytes());
        q
    }

    /// A sector with its subcode. The ones that aren't in a file are empty, but not all zeros on data tracks.
    pub fn read(&self, lba: i32) -> [u8; FULL_SECTOR] {
        let mut out = [0; FULL_SECTOR];
        if lba < -PREGAP {
            return out;
        }
        let run = self.run(lba);
        if let Some((source, at)) = run.from {
            let at = at + (lba - run.lba) as u64 * SECTOR as u64;
            self.sources[source].read(at, &mut out[..SECTOR]).expect("a disc's file became unreadable");
        } else if run.control & DATA_TRACK != 0 {
            out[..12].copy_from_slice(&SYNC);
            out[12..15].copy_from_slice(&time(lba + PREGAP));
            (out[15], out[18], out[22]) = (2, 0x20, 0x20);
            let code = edc(&out[16..2348]);
            out[2348..SECTOR].copy_from_slice(&code.to_le_bytes());
        }
        // Each byte has one bit of each channel: P, which marks gaps, then Q.
        let q = self.position(lba);
        for (i, byte) in out[SECTOR..].iter_mut().enumerate() {
            *byte = if run.pause { 0x80 } else { 0 } | (q[i / 8] >> (7 - i % 8) & 1) << 6;
        }
        // BizHawk puts these bytes where Q would be if the channels weren't mixed. The game gets a broken Q,
        // which is what the copy protection looks for.
        if let Some(patch) = self.patches.get(&lba) {
            out[SECTOR + 12..][..12].copy_from_slice(patch);
        }
        out
    }

    /// What BizHawk writes as "SHA1" in movies: a CRC-32 of the table of contents and the first sectors.
    pub fn bizhawk_hash(&self) -> String {
        let toc = self.toc();
        let mut data = vec![];
        let numbers = [toc.format, toc.first, toc.last].into_iter()
            .chain(toc.tracks[1..].iter().flat_map(|t| [t.control, t.valid, t.lba]));
        data.extend(numbers.flat_map(i32::to_le_bytes));
        (0..26).for_each(|lba| data.extend(&self.read(lba)[..SECTOR]));
        format!("{:08X}", crc32(&data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha1::{Digest, Sha1};

    fn image(sectors: u32, seed: u32) -> Vec<u8> {
        (0..sectors).flat_map(|n| {
            let head = SYNC.into_iter().chain([0, 2, n as u8, 2]);
            head.chain((0..2336).map(move |i| (n * 7 + i * 31 + seed) as u8))
        }).collect()
    }

    fn check(disc: &Disc) -> (String, String) {
        let mut hash = Sha1::new();
        for lba in -160..disc.toc[100].lba + 200 {
            hash.update(disc.read(lba));
        }
        (disc.bizhawk_hash(), format!("{:x}", hash.finalize()))
    }

    /// BizHawk 2.11.1's own library gave these hashes for the same discs.
    #[test]
    fn same_as_bizhawk() {
        let data = image(40, 0);
        let [disc] = &open(&data).unwrap()[..] else { panic!() };
        assert_eq!(check(disc), ("5EEAB190".into(), "ff83022833ea100b2e6446db1b12b1761a64c519".into()));
        assert!(open(&data[1..]).is_err() && open(&data[SECTOR - 1..data.len() - 1]).is_err());

        // Set this to keep the files for BizHawk's library.
        let keep = std::env::var_os("ACEKIT_KEEP_DISCS").map(PathBuf::from);
        let temporary = tempfile::tempdir().unwrap();
        let folder = keep.as_deref().unwrap_or(temporary.path());
        for (name, sectors) in [("a", 60), ("b", 400), ("c", 90), ("d", 700)] {
            std::fs::write(folder.join(format!("{name}.bin")), image(sectors, sectors)).unwrap();
        }
        let sbi = [&b"SBI\0"[..], &[0, 2, 0x10, 1, 0x41, 1, 1, 9, 8, 7, 6, 5, 4, 3], &[0, 2, 0x20, 2, 1, 2, 3],
            &[0, 2, 0x31, 3, 7, 8, 9]].concat();
        std::fs::write(folder.join("protected.sbi"), sbi).unwrap();
        for (name, cue, hash, sectors) in CASES {
            let path = folder.join(format!("{name}.cue"));
            std::fs::write(&path, cue).unwrap();
            let discs = open(&list(&[path]).unwrap()).unwrap();
            let found = check(&discs[0]);
            println!("{name} {} {}", found.0, found.1);
            assert!(keep.is_some() || found == (hash.to_string(), sectors.to_string()), "{name}");
        }
    }

    const CASES: [(&str, &str, &str, &str); 6] = [
        // As Redump has them: one file per track, each with its gap.
        ("redump", "REM x\nCATALOG 0000000000000\nFILE \"a.bin\" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n\
            FILE \"b.bin\" BINARY\n  TRACK 02 AUDIO\n    INDEX 00 00:00:00\n    INDEX 01 00:02:00\n\
            FILE \"c.bin\" BINARY\r\n  TRACK 03 AUDIO\r\n    INDEX 01 00:00:00\r\n", "2C617934", "a63a3478f4ea7e40addb9b28dbc76413082fe212"),
        // All in one file, with gaps inside it, outside it, and none.
        ("single", "FILE \"d.bin\" BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nFLAGS DCP PRE\nPREGAP 00:02:00\n\
            INDEX 01 00:01:00\nTRACK 03 AUDIO\nINDEX 00 00:03:10\nINDEX 01 00:04:10\nINDEX 02 00:05:00\nINDEX 03 00:05:01\n\
            TRACK 04 AUDIO\nFLAGS 4CH\nINDEX 01 00:06:74\nPOSTGAP 00:00:30", "9992E154", "42b8954e2509481426bf21afece9587a6d0015e3"),
        // Data after audio: the start of the gap belongs to the audio.
        ("mixed", "FILE \"a.bin\" BINARY\nTRACK 01 MODE2/2352\nPREGAP 00:02:00\nINDEX 01 00:00:00\n\
            FILE \"c.bin\" BINARY\nTRACK 02 AUDIO\nFLAGS PRE\nINDEX 01 00:00:00\n\
            FILE \"b.bin\" BINARY\nTRACK 03 MODE2/2352\nPREGAP 00:03:00\nINDEX 00 00:00:00\nINDEX 01 00:02:40", "80CC937B", "ec517431e90690f6bac786df6979d1bd42396570"),
        ("mixed-in", "FILE \"c.bin\" BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 00 00:01:00\nINDEX 01 00:01:00\n\
            FILE \"d.bin\" BINARY\nTRACK 03 MODE2/2352\nINDEX 00 00:00:00\nINDEX 01 00:03:20", "52D61238", "77cde71234c155398106748baaf2af4f668e2258"),
        // The part of a file before index 1 is a gap, even if the sheet doesn't say so.
        ("implied", "FILE \"a.bin\" BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00\nFILE \"b.bin\" BINARY\nTRACK 02 AUDIO\nINDEX 01 00:02:00", "B7375563", "c62c97d093ca5ca2295a2618c1bb33d57ce54728"),
        ("protected", "FILE \"b.bin\" BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00", "D5018FDA", "165912f6ff4c0775e0f6e5acc38c8dce9aecaa90"),
    ];

    #[test]
    fn refuses_strange_sheets() {
        let good = "FILE \"a.bin\" BINARY\nTRACK 01 MODE2/2352\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nINDEX 01 00:00:20";
        assert!(parse(good).is_ok());
        for (from, to) in [
            ("a.bin", "../a.bin"), ("a.bin", "a.wav"), ("BINARY", "WAVE"), ("BINARY", "MOTOROLA"), ("01 MODE2/2352", "01 AUDIO"),
            ("MODE2/2352", "MODE1/2352"), ("TRACK 02", "TRACK 03"), ("INDEX 01 00:00:00", "INDEX 01 00:00:01"),
            ("INDEX 01 00:00:20", "INDEX 02 00:00:20"), ("INDEX 01 00:00:20", "INDEX 00 00:00:20"), ("00:00:20", "0:20"),
            ("AUDIO\n", "AUDIO\nFLAGS SCMS\n"), ("AUDIO\n", "AUDIO\nREM session 2\n"), ("AUDIO\n", "AUDIO\nSURPRISE\n"),
            ("TRACK 02", "POSTGAP 00:01:00\nTRACK 02"), ("TRACK 02", "FILE \"b.bin\" BINARY\nFILE \"c.bin\" BINARY\nTRACK 02"),
        ] {
            let bad = good.replacen(from, to, 1);
            assert!(bad != good && parse(&bad).is_err(), "{bad}");
        }
        assert!(parse_sbi(b"SBI\0\0\0\0\x04").is_err() && parse_sbi(b"SBI\0\0\0").is_err() && parse_sbi(b"SBJ\0").is_err());
    }
}
