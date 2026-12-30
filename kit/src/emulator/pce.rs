//! PC Engine, TurboGrafx-16 and SuperGrafx, with or without a CD drive: BizHawk's TurboNyma core, which is Mednafen's,
//! with our patch that reports what the CPU does. See nyma.rs, BizHawk's TurboNyma.cs and nix/turbonyma-hooks.patch.
//!
//! Addresses are the CPU's own, with 16 bits. What is there depends on its 8 page registers.

use std::ffi::{CStr, c_void};

use anyhow::{Context, Result, ensure};
use md5::{Digest, Md5};

use super::{MAX_REGISTERS, Specs, setting};
use super::nyma::{self, COMMAND_POWER, FLAG_CLOSE, FLAG_CONSTANT_SIZE, FLAG_OPEN, Game, Input, Machine, Media, Nyma};
use crate::disc::{self, Kind};

/// Buttons of one pad, and how many there are.
const PAD: u32 = 8;
const PADS: u32 = 5;
const POWER: u64 = 1 << (PAD * PADS);
const OPEN: u64 = POWER << 1;
const CLOSE: u64 = POWER << 2;
/// Where the number of the disc is.
const DISC: u32 = 48;
/// What the core draws when it stretches lines, of which this keeps every second pixel, and shows every line twice.
const RAW_WIDTH: usize = 1024;
const RAW_HEIGHT: usize = 232;

/// The settings that the core asks for, with BizHawk's defaults, except for save memory: see `cartridge`.
/// See also Mednafen's pce.cpp.
const SETTINGS: &[(&CStr, &CStr)] = &[
    (c"pce.input.multitap", c"1"),
    (c"pce.slstart", c"4"),
    (c"pce.slend", c"235"),
    (c"pce.h_overscan", c"0"),
    (c"pce.mouse_sensitivity", c"0.50"),
    (c"pce.disable_softreset", c"0"),
    (c"pce.disable_bram_cd", c"0"),
    (c"pce.forcesgx", c"0"),
    (c"pce.arcadecard", c"1"),
    (c"pce.nospritelimit", c"0"),
    (c"pce.cdbios", c"syscard3.pce"),
    (c"pce.gecdbios", c"gecard.pce"),
    (c"pce.psgrevision", c"match"),
    (c"pce.cdpsgvolume", c"100"),
    (c"pce.cddavolume", c"100"),
    (c"pce.adpcmvolume", c"100"),
    (c"pce.adpcmextraprec", c"0"),
    (c"pce.resamp_quality", c"3"),
    (c"pce.resamp_rate_error", c"0.0000009"),
    (c"pce.vramsize", c"32768"),
];

/// Its clock is the master clock, of which the CPU gets a third when it is fast. Registers are pc, a, x, y, s, p, and
/// the 8 pages.
static MACHINE: Machine = Machine {
    folder: "ACEKIT_TURBONYMA",
    file: c"turbo.wbx",
    settings: SETTINGS,
    devices: &[c"gamepad"; PADS as usize],
    specs: Specs {
        width: RAW_WIDTH / 2, height: RAW_HEIGHT * 2, clock: 21_477_273, fps: (1_003_715_493, 1 << 24),
        keys: (POWER - 1) | OPEN | CLOSE | 0xFF << DISC, power: POWER,
    },
    pixels: RAW_WIDTH * RAW_HEIGHT,
    input,
    canonical: |addr| addr & 0xFFFF,
    registers: |raw, _| {
        let mut out = [0; MAX_REGISTERS];
        out[..14].copy_from_slice(&raw[..14]);
        out
    },
    pc: 0,
    on_exec: nyma::on_exec as *const c_void,
    on_write: on_write as *const c_void,
};

extern "C" fn on_write(addr: u32) {
    nyma::written(addr, 1);
}

fn input(buttons: u64) -> Input {
    let given = |bit: u64, value: i32| if buttons & bit != 0 { value } else { 0 };
    let mut input = Input {
        flags: FLAG_CONSTANT_SIZE | given(OPEN, FLAG_OPEN) | given(CLOSE, FLAG_CLOSE), command: given(POWER, COMMAND_POWER),
        disc: i32::from((buttons >> DISC) as i8), ..Input::default()
    };
    // Our bits are in the core's own order. Its second byte is for pads with more buttons.
    for (port, &pad) in buttons.to_le_bytes()[..PADS as usize].iter().enumerate() {
        input.pads[port * 2] = pad;
    }
    input
}

/// A HuCard. `console` is "PCE" or "TG16", which the core doesn't tell apart, or "SGX".
pub fn cartridge(rom: &[u8], console: &str) -> Result<Nyma> {
    ensure!(rom.len() >= 0x2000, "a HuCard has at least 8 KiB");
    // BizHawk removes it before it hashes the game.
    ensure!(rom.len() % 1024 != 512, "this ROM has an extra 512 bytes at the start, from the device that copied it: remove them");
    let hash = format!("{:X}", Md5::digest(rom));
    let known = std::fs::read_to_string(format!("{}/save-memory.txt", setting(MACHINE.folder)?))?;
    let save = if known.lines().any(|known| known == hash) { c"0" } else { c"1" };
    // The file name's extension decides whether the console is a SuperGrafx.
    let supergrafx = console == "SGX";
    let mut made = Nyma::new(Game {
        machine: &MACHINE, media: Media::Rom(rom.to_vec(), if supergrafx { c"sgx" } else { c"pce" }), firmware: vec![],
        settings: vec![(c"pce.disable_bram_hucard", save)],
    })?;
    // The core knows some SuperGrafx games by their checksum.
    ensure!((made.area(c"Main Memory")? == 0x8000) == supergrafx, "this game is for a SuperGrafx (SGX)");
    Ok(made)
}

/// A game on CD. `card` is the System Card, the HuCard that starts it.
pub fn cd(rom: &[u8], card: &[u8]) -> Result<Nyma> {
    // The first 8 KiB end with where the console starts, which is in the same 8 KiB, from $E000.
    let starts = |card: &[u8]| card.get(0x1FFF).is_some_and(|high| *high >= 0xE0);
    if !starts(card) {
        let turned: Vec<u8> = card.iter().map(|b| b.reverse_bits()).collect();
        ensure!(!starts(&turned), "this System Card has the bits of each byte in reverse, as some copies of American ones do: see its page");
        anyhow::bail!("this is not a System Card");
    }
    let made = Nyma::new(Game {
        machine: &MACHINE, media: Media::Discs(disc::open(rom, Kind::PcEngine)?), firmware: vec![(c"FIRMWARE:syscard3.pce", card.to_vec())],
        settings: vec![],
    });
    made.context("only the usual System Card works, and not the one for Games Express")
}
