//! Saturn: BizHawk's Saturnus core, which is Mednafen's, with our patch that reports what the two main processors do.
//! See nyma.rs, BizHawk's Saturnus.cs and nix/saturnus-hooks.patch.
//!
//! Either of the two can run a payload. In a trace, the second one's addresses have their lowest bit set. A write watch
//! sees what these two write, but not what hardware copies to memory (DMA), such as data from the disc.

use std::ffi::{CStr, c_void};

use anyhow::Result;

use super::{MAX_REGISTERS, Specs};
use super::nyma::{self, COMMAND_POWER, FLAG_CLOSE, FLAG_OPEN, Game, Input, Machine, Media, Nyma};
use crate::disc::{self, Kind};

/// Buttons of one pad.
const PAD: u32 = 13;
const POWER: u64 = 1 << (2 * PAD);
const OPEN: u64 = POWER << 1;
const CLOSE: u64 = POWER << 2;
/// Where the number of the disc is.
const DISC: u32 = 32;
/// The core's bit for each of a pad's: b, c, a, start, up, down, left, right, l, z, y, x, r.
const BITS: [u8; PAD as usize] = [8, 9, 10, 11, 4, 5, 6, 7, 15, 0, 1, 2, 3];

/// The settings that the core asks for, with BizHawk's defaults. See Saturnus.cs and Mednafen's ss.cpp.
const SETTINGS: &[(&CStr, &CStr)] = &[
    (c"ss.bios_jp", c"$J"),
    (c"ss.bios_na_eu", c"$U"),
    (c"ss.bios_stv_jp", c"$STV_J"),
    (c"ss.bios_stv_na", c"$STV_U"),
    (c"ss.bios_stv_eu", c"$STV_E"),
    (c"ss.scsp.resamp_quality", c"4"),
    (c"ss.region_autodetect", c"1"),
    (c"ss.region_default", c"jp"),
    (c"ss.input.mouse_sensitivity", c"0.50"),
    (c"ss.input.sport1.multitap", c"0"),
    (c"ss.input.sport2.multitap", c"0"),
    (c"ss.input.port1.gun_chairs", c"0xFF0000"),
    (c"ss.input.port2.gun_chairs", c"0x00FF00"),
    (c"ss.input.port3.gun_chairs", c"0xFF00FF"),
    (c"ss.input.port4.gun_chairs", c"0xFF8000"),
    (c"ss.input.port5.gun_chairs", c"0xFFFF00"),
    (c"ss.input.port6.gun_chairs", c"0x00FFFF"),
    (c"ss.input.port7.gun_chairs", c"0x0080FF"),
    (c"ss.input.port8.gun_chairs", c"0x8000FF"),
    (c"ss.input.port9.gun_chairs", c"0xFF80FF"),
    (c"ss.input.port10.gun_chairs", c"0x00FF80"),
    (c"ss.input.port11.gun_chairs", c"0x8080FF"),
    (c"ss.input.port12.gun_chairs", c"0xFF8080"),
    (c"ss.smpc.autortc", c"1"),
    (c"ss.smpc.autortc.lang", c"english"),
    (c"ss.cart", c"auto"),
    (c"ss.cart.auto_default", c"backup"),
    (c"ss.cart.kof95_path", c"$KOF"),
    (c"ss.cart.ultraman_path", c"$ULTRA"),
    (c"ss.cart.satar4mp_path", c"$SATAR"),
    (c"ss.midi", c"none"),
    (c"ss.bios_sanity", c"1"),
    (c"ss.cd_sanity", c"1"),
    (c"ss.slstart", c"0"),
    (c"ss.slend", c"239"),
    (c"ss.h_overscan", c"1"),
    (c"ss.h_blend", c"0"),
    (c"ss.correct_aspect", c"1"),
    (c"ss.slstartp", c"0"),
    (c"ss.slendp", c"255"),
    (c"ss.affinity.vdp2", c"0"),
    (c"ss.dbg_exe_cdpath", c""),
    (c"ss.dbg_cem", c"auto"),
    (c"ss.dbg_hh", c"auto"),
];

const PADS: &CStr = c"gamepad";
/// Registers are r0-r15, pc, pr, sr, gbr, vbr, mach and macl, and then which processor it is: 0 or 1.
const NTSC: Machine = Machine {
    folder: "ACEKIT_SATURNUS",
    file: c"ss.wbx",
    settings: SETTINGS,
    // All but the first two are for adapters that aren't there.
    devices: &[PADS, PADS, PADS, PADS, PADS, PADS, PADS, PADS, PADS, PADS, PADS, PADS, c"builtin"],
    specs: Specs {
        width: 704, height: 480, clock: 1_746_818_182, fps: (1_004_670_503, 1 << 24),
        keys: (POWER - 1) | OPEN | CLOSE | 0xFF << DISC, power: POWER,
    },
    pixels: 704 * 576,
    input,
    canonical,
    registers,
    pc: 16,
    on_exec: on_exec as *const c_void,
    on_write: nyma::on_write as *const c_void,
};
static CONSOLE: Machine = NTSC;
static CONSOLE_PAL: Machine = Machine {
    specs: Specs { height: 512, clock: 1_734_687_500, fps: (838_190_247, 1 << 24), ..NTSC.specs }, ..NTSC
};

/// The processors see memory twice: through their caches, and from 0x20000000 without them. Fast RAM is repeated until
/// 0x07FFFFFF. Name everything by its first place.
fn canonical(addr: u32) -> u32 {
    match addr >> 29 {
        0 | 1 => match addr & 0x07FF_FFFF {
            fast if fast >= 0x0600_0000 => 0x0600_0000 | fast & 0xF_FFFF,
            other => other,
        },
        _ => addr,
    }
}

fn registers(raw: &[u32], inside: bool) -> [u32; MAX_REGISTERS] {
    let mut out = [0; MAX_REGISTERS];
    out[..16].copy_from_slice(&raw[..16]);
    // Between frames, only the place is known where instructions are fetched.
    out[16] = if inside { canonical(raw[16]) } else { canonical(raw[17]) };
    out[17..24].copy_from_slice(&raw[18..25]);
    out
}

/// With whether the processor runs something older than what is in memory now.
extern "C" fn on_exec(pc: u32, stale: u32) {
    nyma::marked(pc, |raw| raw[24], || stale == 0);
}

fn input(buttons: u64) -> Input {
    let given = |bit: u64, value: i32| if buttons & bit != 0 { value } else { 0 };
    let mut input = Input {
        flags: given(OPEN, FLAG_OPEN) | given(CLOSE, FLAG_CLOSE), command: given(POWER, COMMAND_POWER),
        disc: i32::from((buttons >> DISC) as i8), ..Input::default()
    };
    for pad in 0..2 {
        let held = buttons >> (pad * PAD);
        let bits: u16 = (0..).zip(BITS).filter(|(i, _)| held >> i & 1 != 0).map(|(_, bit)| 1 << bit).sum();
        input.pads[pad as usize * 2..][..2].copy_from_slice(&bits.to_le_bytes());
    }
    input
}

/// `console` is "SAT_US", "SAT_JP" or "SAT_EU". The core picks the console by the disc.
pub fn new(rom: &[u8], console: &str, bios: &[u8]) -> Result<Nyma> {
    let (machine, name) = match console {
        "SAT_US" => (&CONSOLE, c"FIRMWARE:$U"),
        "SAT_EU" => (&CONSOLE_PAL, c"FIRMWARE:$U"),
        _ => (&CONSOLE, c"FIRMWARE:$J"),
    };
    Nyma::new(Game {
        machine, media: Media::Discs(disc::open(rom, Kind::Saturn)?), firmware: vec![(name, bios.to_vec())], settings: vec![],
    })
}
