//! PlayStation discs, exactly as BizHawk hands them to its core. See BizHawk.Emulation.DiscSystem.
//!
//! Only discs with one data track, as the .bin file of a .bin and .cue pair with 2352 bytes per sector.

use anyhow::{Result, ensure};

use crate::bk2::crc32;

pub const SECTOR: usize = 2352;
/// With the subcode, which has the position on the disc.
pub const FULL_SECTOR: usize = SECTOR + 96;
/// Sectors before the first one of the track.
const PREGAP: i32 = 150;
const SYNC: [u8; 12] = [0, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0];
/// CD-ROM XA, which is what BizHawk calls every disc with a mode 2 track.
const SESSION_FORMAT: i32 = 0x20;
const DATA_TRACK: i32 = 4;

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

pub struct Disc<'a>(&'a [u8]);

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

impl<'a> Disc<'a> {
    pub fn new(data: &'a [u8]) -> Result<Self> {
        ensure!(data.len() >= 26 * SECTOR && data.len().is_multiple_of(SECTOR) && data.len() / SECTOR < 100 * 60 * 75,
            "not a disc image with 2352 bytes per sector");
        ensure!(data.starts_with(&SYNC) && data[15] == 2, "the disc does not start with a MODE2/2352 track");
        Ok(Self(data))
    }

    fn sectors(&self) -> i32 {
        (self.0.len() / SECTOR) as i32
    }

    pub fn toc(&self) -> Toc {
        let mut tracks = [Track::default(); 101];
        tracks[1] = Track { adr: 1, control: DATA_TRACK, lba: 0, valid: 1 };
        tracks[100] = Track { adr: 1, control: 0, lba: self.sectors(), valid: 1 }; // Where the disc ends.
        Toc { first: 1, last: 1, format: SESSION_FORMAT, tracks }
    }

    /// A sector with its subcode. The ones before and after the track are empty, but not all zeros.
    pub fn read(&self, lba: i32) -> [u8; FULL_SECTOR] {
        let mut out = [0; FULL_SECTOR];
        if lba < -PREGAP {
            return out;
        }
        let end = self.sectors();
        let inside = (0..end).contains(&lba);
        if inside {
            out[..SECTOR].copy_from_slice(&self.0[lba as usize * SECTOR..][..SECTOR]);
        } else {
            out[..12].copy_from_slice(&SYNC);
            out[12..15].copy_from_slice(&time(lba + PREGAP));
            (out[15], out[18], out[22]) = (2, 0x20, 0x20);
            let code = edc(&out[16..2348]);
            out[2348..SECTOR].copy_from_slice(&code.to_le_bytes());
        }

        let (track, index, relative, absolute) = match lba {
            ..0 => (1, 0, lba, lba + PREGAP),
            _ if inside => (1, 1, lba, lba + PREGAP),
            _ => (0xAA, 1, lba - end, lba), // BizHawk doesn't add the pregap here.
        };
        let mut q = [0x41, track, index, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        q[3..6].copy_from_slice(&time(relative));
        q[7..10].copy_from_slice(&time(absolute));
        let check = !crc16(&q[..10]);
        q[10..].copy_from_slice(&check.to_be_bytes());
        // Each byte has one bit of each channel: P, which marks gaps, then Q.
        for (i, byte) in out[SECTOR..].iter_mut().enumerate() {
            *byte = if inside { 0 } else { 0x80 } | (q[i / 8] >> (7 - i % 8) & 1) << 6;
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
        data.extend(&self.0[..26 * SECTOR]);
        format!("{:08X}", crc32(&data))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha1::{Digest, Sha1};

    /// BizHawk 2.11.1's own library gave these hashes for the same disc.
    #[test]
    fn same_as_bizhawk() {
        let mut data = vec![];
        for n in 0..40u32 {
            data.extend(SYNC);
            data.extend([0, 2, n as u8, 2]);
            data.extend((0..2336).map(|i| (n * 7 + i * 31) as u8));
        }
        let disc = Disc::new(&data).unwrap();
        let mut hash = Sha1::new();
        for lba in -160..disc.sectors() + 200 {
            hash.update(disc.read(lba));
        }
        assert_eq!(format!("{:x}", hash.finalize()), "ff83022833ea100b2e6446db1b12b1761a64c519");
        assert_eq!(disc.bizhawk_hash(), "5EEAB190");
        assert!(Disc::new(&data[1..]).is_err() && Disc::new(&data[SECTOR - 1..data.len() - 1]).is_err());
    }
}
