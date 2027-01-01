//! The supported systems: emulator, payload type, and where payloads may go.

use anyhow::{Context, Result};

use crate::bk2::Bios;
use crate::emulator::{Emulator, genesis::Genesis, melonds::NintendoDs, mgba::GameBoyAdvance, n64::Nintendo64, ngpc, pce, psx::PlayStation, quicknes::Nes, sameboy::GameBoy, saturn, snes::Snes, wonderswan::WonderSwan};
use crate::payloads::{self, Expect, Maker};

pub struct System {
    pub name: &'static str,
    pub consoles: &'static [&'static str],
    pub payload: Maker,
    pub expect: Expect,
    /// (start, end) ranges. A payload must fit inside one.
    pub ram: &'static [(i64, i64)],
    pub align: i64,
    /// The same for every game, so that solves compare. A task can only lower it.
    pub payload_size: usize,
}

pub static SYSTEMS: [System; 13] = [
    System {
        name: "gameboy", consoles: &["DMG_B", "CGB_E"], payload: payloads::sm83, expect: payloads::expect_sm83,
        ram: &[(0x8000, 0x10000)], align: 1, payload_size: 64,
    },
    System {
        name: "gba", consoles: &["AGB"], payload: payloads::arm, expect: payloads::expect_arm,
        ram: &[(0x0200_0000, 0x0204_0000), (0x0300_0000, 0x0300_8000)], align: 4, payload_size: 256,
    },
    System {
        name: "genesis", consoles: &["MD1_US", "SCD_US", "SCD_JP", "SCD_EU"], payload: payloads::m68k, expect: payloads::expect_m68k,
        // Work RAM, and what the Sega CD adds: a part of the second processor's RAM, and the RAM that they share.
        ram: &[(0xFF_0000, 0x100_0000), (0x02_0000, 0x04_0000), (0x20_0000, 0x24_0000)], align: 2, payload_size: 256,
    },
    // RAM with the Expansion Pak, by its usual, cached addresses.
    System {
        name: "n64", consoles: &["N64_US", "N64_JP", "N64_EU"], payload: payloads::vr4300, expect: payloads::expect_vr4300,
        ram: &[(0x8000_0000, 0x8080_0000)], align: 4, payload_size: 256,
    },
    // Either processor can run a payload. The ARM9's instruction memory (ITCM), main RAM, and the RAM
    // that the ARM7 usually has for itself.
    System {
        name: "nds", consoles: &["NTR"], payload: payloads::arm, expect: payloads::expect_arm,
        ram: &[(0x01FF_8000, 0x0200_0000), (0x0200_0000, 0x0240_0000), (0x037F_8000, 0x0381_0000)], align: 4,
        payload_size: 256,
    },
    System {
        name: "nes", consoles: &["NES_US"], payload: payloads::mos6502, expect: payloads::expect_mos6502,
        ram: &[(0x0000, 0x0800), (0x6000, 0x8000)], align: 1, payload_size: 64,
    },
    // Work RAM, and what it shares with the sound processor.
    System {
        name: "ngpc", consoles: &["NGPC"], payload: payloads::tlcs900h, expect: payloads::expect_tlcs900h,
        ram: &[(0x4000, 0x8000)], align: 1, payload_size: 64,
    },
    // The PC Engine, the TurboGrafx-16 and the SuperGrafx, and the first two with a CD drive. A game decides where its RAM is: usually from $2000.
    System {
        name: "pce", consoles: &["TG16", "PCE", "SGX", "TG16_CD", "PCE_CD"], payload: payloads::huc6280, expect: payloads::expect_huc6280,
        ram: &[(0x0000, 0x1_0000)], align: 1, payload_size: 64,
    },
    // Main RAM, by its usual, cached addresses.
    System {
        name: "psx", consoles: &["PSX_US", "PSX_JP", "PSX_EU"], payload: payloads::mips, expect: payloads::expect_mips,
        ram: &[(0x8000_0000, 0x8020_0000)], align: 4, payload_size: 256,
    },
    // Fast and slow RAM, by their usual, cached addresses. Either of the two main processors can run a payload.
    System {
        name: "saturn", consoles: &["SAT_US", "SAT_JP", "SAT_EU"], payload: payloads::sh2, expect: payloads::expect_sh2,
        ram: &[(0x0600_0000, 0x0610_0000), (0x0020_0000, 0x0030_0000)], align: 4, payload_size: 256,
    },
    // The Master System, and the Game Gear, which is nearly the same. Cartridge RAM, if there is any, and work RAM.
    System {
        name: "sms", consoles: &["SMS_US", "SMS_JP", "SMS_EU", "GG_US", "GG_JP"], payload: payloads::z80,
        expect: payloads::expect_z80, ram: &[(0x8000, 0xC000), (0xC000, 0xE000)], align: 1, payload_size: 64,
    },
    System {
        name: "snes", consoles: &["SNES_US", "SNES_EU"], payload: payloads::wdc65816, expect: payloads::expect_wdc65816,
        ram: &[(0x7E_0000, 0x80_0000), (0x00_3000, 0x00_3800), (0x40_0000, 0x44_0000)], align: 1, payload_size: 64,
    },
    // Work RAM, of which the first WonderSwan has a quarter (see Task::has_ram), and the cartridge's.
    System {
        name: "wonderswan", consoles: &["WS", "WSC"], payload: payloads::v30mz, expect: payloads::expect_v30mz,
        ram: &[(0x0_0000, 0x1_0000), (0x1_0000, 0x2_0000)], align: 1, payload_size: 64,
    },
];

impl System {
    pub fn get(name: &str) -> Option<&'static System> {
        SYSTEMS.iter().find(|s| s.name == name)
    }
}

pub fn open(console: &str, rom: &[u8], bios: Option<Bios>) -> Result<Box<dyn Emulator>> {
    Ok(match console {
        "AGB" => Box::new(GameBoyAdvance::new(rom, bios.context("this console needs a BIOS")?.files)?),
        "MD1_US" | "SMS_US" | "SMS_JP" | "SMS_EU" | "GG_US" | "GG_JP" => Box::new(Genesis::new(rom, console)?),
        "SCD_US" | "SCD_JP" | "SCD_EU" => Box::new(Genesis::cd(rom, console, bios.context("this console needs a BIOS")?.files)?),
        "N64_US" | "N64_JP" | "N64_EU" => Box::new(Nintendo64::new(rom, console)?),
        "NTR" => Box::new(NintendoDs::new(rom, bios)?),
        "PSX_US" | "PSX_JP" | "PSX_EU" => Box::new(PlayStation::new(console, rom, bios.context("this console needs a BIOS")?.files)?),
        "SNES_US" | "SNES_EU" => Box::new(Snes::new(rom, console)?),
        "TG16" | "PCE" | "SGX" => Box::new(pce::cartridge(rom, console)?),
        "TG16_CD" | "PCE_CD" => Box::new(pce::cd(rom, bios.context("this console needs a BIOS")?.files)?),
        "NES_US" => Box::new(Nes::new(rom)?),
        "SAT_US" | "SAT_JP" | "SAT_EU" => Box::new(saturn::new(rom, console, bios.context("this console needs a BIOS")?.files)?),
        "NGPC" => Box::new(ngpc::new(rom)?),
        "WS" | "WSC" => Box::new(WonderSwan::new(rom, console)?),
        _ => Box::new(GameBoy::new(rom, console, bios)?),
    })
}
