//! Zip archives, as far as movies need them. Reading refuses anything that two programs could
//! understand differently, such as duplicate names or extra data at the start.

use std::io::{Read, Write};

use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, Crc, read::DeflateDecoder, write::DeflateEncoder};

pub struct Entry<'a> {
    pub name: String,
    method: u16,
    crc: u32,
    size: usize,
    data: &'a [u8],
}

fn number(data: &[u8], at: usize, bytes: usize) -> Result<usize> {
    let field = data.get(at..at.saturating_add(bytes)).context("it ends too early")?;
    Ok(field.iter().rev().fold(0, |n, &b| n << 8 | b as usize))
}

/// The files in an archive of at most `max` files.
pub fn read(data: &[u8], max: usize) -> Result<Vec<Entry<'_>>> {
    let end = (0..=data.len().saturating_sub(22)).rev().take(1 << 16)
        .find(|&i| data[i..].starts_with(b"PK\x05\x06")).context("not a zip file")?;
    ensure!(end + 22 + number(data, end + 20, 2)? == data.len(), "data after its end");
    let (disks, count) = (number(data, end + 4, 4)?, number(data, end + 10, 2)?);
    ensure!(disks == 0 && number(data, end + 8, 2)? == count, "split archive");
    ensure!(count <= max, "too many files");
    let mut at = number(data, end + 16, 4)?;
    ensure!(at + number(data, end + 12, 4)? == end, "its file list is not where it says");

    let mut entries: Vec<Entry> = vec![];
    for _ in 0..count {
        ensure!(data.get(at..).is_some_and(|d| d.starts_with(b"PK\x01\x02")), "broken file list");
        let field = |offset, bytes| number(data, at + offset, bytes);
        ensure!(field(8, 2)? & 1 == 0, "encrypted files");
        let (packed, size, local) = (field(20, 4)?, field(24, 4)?, field(42, 4)?);
        let name_len = field(28, 2)?;
        let name = data.get(at + 46..at + 46 + name_len).context("broken name")?;
        let name = std::str::from_utf8(name).context("broken name")?.to_string();
        ensure!(!entries.iter().any(|e| e.name == name), "duplicate files");
        ensure!(data.get(local..).is_some_and(|d| d.starts_with(b"PK\x03\x04")), "broken file");
        let (local_name, extra) = (number(data, local + 26, 2)?, number(data, local + 28, 2)?);
        let start = local + 30 + local_name + extra;
        ensure!(data.get(local + 30..local + 30 + local_name) == Some(name.as_bytes()), "a file with two names");
        entries.push(Entry {
            name, method: field(10, 2)? as u16, crc: field(16, 4)? as u32, size,
            data: data.get(start..start.saturating_add(packed)).context("it ends too early")?,
        });
        at += 46 + name_len + field(30, 2)? + field(32, 2)?;
    }
    ensure!(at == end, "broken file list");
    Ok(entries)
}

impl Entry<'_> {
    pub fn unpack(&self, max: usize) -> Result<Vec<u8>> {
        ensure!(self.size <= max, "too large");
        let mut out = vec![];
        match self.method {
            0 => out.extend_from_slice(self.data),
            8 => {
                DeflateDecoder::new(self.data).take(max as u64 + 1).read_to_end(&mut out)?;
            }
            _ => bail!("unknown compression"),
        }
        let mut crc = Crc::new();
        crc.update(&out);
        ensure!(out.len() == self.size && crc.sum() == self.crc, "damaged");
        Ok(out)
    }
}

/// A new archive. The date is fixed, to keep it reproducible.
pub fn write(files: &[(&str, String)]) -> Vec<u8> {
    let (mut out, mut list) = (vec![], vec![]);
    for (name, text) in files {
        let mut packed = DeflateEncoder::new(vec![], Compression::default());
        packed.write_all(text.as_bytes()).expect("writing to memory");
        let packed = packed.finish().expect("writing to memory");
        let mut crc = Crc::new();
        crc.update(text.as_bytes());
        let mut common = vec![20, 0, 0, 0, 8, 0, 0, 0, 0x21, 0]; // Version, flags, method, 1980-01-01.
        for n in [crc.sum(), packed.len() as u32, text.len() as u32, name.len() as u32] {
            common.extend(n.to_le_bytes()); // The name's length, and no extra field.
        }
        let at = out.len() as u32;
        out.extend(b"PK\x03\x04");
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(packed);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&common);
        list.extend([0; 10]); // No comment, disk 0, no attributes.
        list.extend(at.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (count, at) = ((files.len() as u16).to_le_bytes(), out.len() as u32);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count);
    out.extend(count);
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(at.to_le_bytes());
    out.extend([0, 0]);
    out
}
