//! Neo Geo Pocket Color: BizHawk's NeoPop core, which is Mednafen's, with our patch that reports what the CPU does.
//! See nyma.rs, BizHawk's NeoGeoPort.cs and nix/ngp-hooks.patch.
//!
//! A write watch sees what the CPU writes, but also what the built-in BIOS and hardware do (DMA).

use std::ffi::c_void;

use anyhow::{Result, ensure};

use super::{MAX_REGISTERS, Specs};
use super::nyma::{self, COMMAND_POWER, Game, Input, Machine, Media, Nyma};

const POWER: u64 = 1 << 7;

/// Registers are pc, sr, then xwa, xbc, xde and xhl of the bank in use, and xix, xiy, xiz and xsp.
static MACHINE: Machine = Machine {
    folder: "ACEKIT_NGP",
    file: c"ngp.wbx",
    settings: &[(c"ngp.language", c"english")],
    devices: &[c"gamepad"],
    specs: Specs { width: 160, height: 152, clock: 6_144_000, fps: (1_010_877_857, 1 << 24), keys: POWER - 1, power: POWER },
    pixels: 160 * 152,
    input: |buttons| {
        let mut input = Input { command: if buttons & POWER != 0 { COMMAND_POWER } else { 0 }, ..Input::default() };
        input.pads[0] = (buttons & (POWER - 1)) as u8; // Our bits are in the core's own order.
        input
    },
    canonical: |addr| addr & 0xFF_FFFF,
    registers: |raw, _| {
        let mut out = [0; MAX_REGISTERS];
        out[..10].copy_from_slice(&raw[..10]);
        out
    },
    pc: 0,
    on_exec: nyma::on_exec as *const c_void,
    on_write: nyma::on_write as *const c_void,
};

pub fn new(rom: &[u8]) -> Result<Nyma> {
    // The core reads the header without looking at the size first.
    ensure!(rom.len() >= 0x40 && rom.len() <= 4 << 20, "a Neo Geo Pocket ROM has at most 4 MiB");
    Nyma::new(Game { machine: &MACHINE, media: Media::Rom(rom.to_vec(), c"ngc"), firmware: vec![], settings: vec![] })
}
