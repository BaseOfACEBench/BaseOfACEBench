//! BizHawk movies (.bk2).
//!
//! Reading is stricter than BizHawk: anything ambiguous, or that could change the starting state of
//! the machine, is rejected.

use std::{collections::HashMap, io};

use anyhow::{Context, Result, anyhow, bail, ensure};
use flate2::Crc;
use serde::Serialize;
use serde_json::{Map, Serializer, Value, json, ser::Formatter};
use sha1::{Digest, Sha1};

use crate::{disc::{self, Kind}, zip};

/// The CRC-32s of the DS's original BIOS files.
const DS_ARM9_BIOS: u32 = 0x2AB2_3573;
pub const DS_ARM7_BIOS: u32 = 0x1280_F0D5;

const MAX_FILES: usize = 32;
const MAX_LUMP: usize = 64 << 20;
const MAX_SUBTITLES: usize = 100;

/// Subtitles with these messages tell the renderer what is happening.
pub const ACE_START: &str = "ACE start";
pub const PAYLOAD_ENTRY: &str = "Payload entry";

/// What an analog input may do.
#[derive(Clone, Copy)]
enum Axis {
    /// It must stay at zero.
    Zero,
    /// It does nothing. BizHawk writes this value.
    Unused(u32),
    /// An analog stick: 8 bits of the input mask, from this one. They are the distance from the middle, so
    /// that a mask of 0 leaves the stick alone: 128 is 0, and 255 is 127, and 127 is 255.
    Stick(u32),
    /// The same, but BizHawk writes the distance: -128 to 127.
    SignedStick(u32),
    /// The number of the disc that Close Tray puts in, or -1 for none: 8 bits of the input mask, from this one.
    Disc(u32),
    /// 8 bits of the input mask, from this one: its limit, and what BizHawk writes without a touch.
    Touch(u32, u32, u32),
}

/// How BizHawk describes one machine in a movie.
pub struct Console {
    pub name: &'static str,
    pub platform: &'static str,
    pub core: &'static str,
    /// Bit n of an input mask is `buttons[n]`. Power power-cycles the console on that frame.
    pub buttons: &'static [&'static str],
    /// Groups of (button, letter), in the order BizHawk writes them.
    pub groups: &'static [&'static [(&'static str, char)]],
    pub sync_type: &'static str,
    /// With the number of the group that each is in. They come before its buttons.
    axes: &'static [(usize, &'static str, Axis)],
    /// Settings BizHawk overrides while a movie plays, so their values don't matter.
    ignored: &'static [&'static str],
    /// Settings that a movie must state, as BizHawk's default is another machine.
    required: &'static [&'static str],
    /// What BizHawk puts before the first player's names, which are in the second group.
    pub player: &'static str,
    /// The headers in which BizHawk's movies name the console's BIOS files.
    pub bios: &'static [&'static str],
    /// Whether BizHawk has no replacement for them.
    pub needs_bios: bool,
    /// BizHawk's names of buttons that aren't just ours with capital letters.
    names: &'static [(&'static str, &'static str)],
}

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = Crc::new();
    crc.update(data);
    crc.sum()
}

/// A console's BIOS files, one after the other, and how it starts with them.
#[derive(Clone, Copy)]
pub struct Bios<'a> {
    pub files: &'a [u8],
    /// Start the DS's firmware, which then starts the game, as when a real DS is switched on.
    pub boot_firmware: bool,
}

const SAMEBOY: Console = Console {
    name: "DMG_B",
    platform: "GB",
    core: "SameBoy",
    buttons: &["right", "left", "up", "down", "a", "b", "select", "start", "power"],
    groups: &[&[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("start", 'S'), ("select", 's'),
        ("b", 'B'), ("a", 'A'), ("power", 'P')]],
    sync_type: "BizHawk.Emulation.Cores.Nintendo.Sameboy.Sameboy+SameboySyncSettings, BizHawk.Emulation.Cores",
    axes: &[],
    ignored: &[],
    required: &["ConsoleMode"],
    player: "",
    bios: &["GB_Firmware_World"],
    needs_bios: false,
    names: &[],
};

/// The Color, whose owner's name and birthday are BizHawk's defaults.
const WONDERSWAN: Console = Console {
    name: "WSC",
    platform: "WSWAN",
    core: "Cygne/Mednafen",
    // The core reads the first 11 in games that are played with the console level, and the second 11, for the
    // same buttons, in games that are played with it upright.
    buttons: &["x1", "x2", "x3", "x4", "y1", "y2", "y3", "y4", "start", "a", "b", "p2 x1", "p2 x2", "p2 x3", "p2 x4",
        "p2 y1", "p2 y2", "p2 y3", "p2 y4", "p2 start", "p2 a", "p2 b", "power"],
    // Rotate is BizHawk's switch between the two, and no button of the console. So it can't be used.
    groups: &[&[("power", 'P'), ("rotate", 'R')],
        &[("x1", '1'), ("x2", '2'), ("x3", '3'), ("x4", '4'), ("y1", '1'), ("y2", '2'), ("y3", '3'), ("y4", '4'),
            ("start", 'S'), ("b", 'B'), ("a", 'A')],
        &[("p2 x1", '1'), ("p2 x2", '2'), ("p2 x3", '3'), ("p2 x4", '4'), ("p2 y1", '1'), ("p2 y2", '2'), ("p2 y3", '3'),
            ("p2 y4", '4'), ("p2 start", 'S'), ("p2 b", 'B'), ("p2 a", 'A')]],
    sync_type: "BizHawk.Emulation.Cores.WonderSwan.WonderSwan+SyncSettings, BizHawk.Emulation.Cores",
    axes: &[],
    ignored: &[],
    required: &["Color"],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[],
};

/// A North American console without a boot ROM, and one 3-button pad.
const GENESIS: Console = Console {
    name: "MD1_US",
    platform: "GEN",
    core: "Genplus-gx",
    buttons: &["up", "down", "left", "right", "b", "c", "a", "start", "reset", "power"],
    groups: &[&[("power", 'P'), ("reset", 'r')], &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'),
        ("a", 'A'), ("b", 'B'), ("c", 'C'), ("start", 'S')]],
    sync_type: GENPLUS_SETTINGS,
    axes: &[],
    ignored: &[],
    required: &["ControlTypeRight", "Region"],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[],
};
/// The same with a CD drive. BizHawk's two buttons for discs change to the one before or after, and before the first is none.
const SEGA_CD: Console = Console {
    name: "SCD_US",
    buttons: &["up", "down", "left", "right", "b", "c", "a", "start", "reset", "power", "previous disk", "next disk"],
    groups: &[&[("power", 'P'), ("reset", 'r'), ("previous disk", '<'), ("next disk", '>')], GENESIS.groups[1]],
    bios: &["GEN_Firmware_CD_BIOS_US"],
    needs_bios: true,
    ..GENESIS
};

/// A North American Master System without a BIOS, and two standard pads.
const MASTER_SYSTEM: Console = Console {
    name: "SMS_US",
    platform: "SMS",
    core: "Genplus-gx",
    // The first 12 are in the order that the console reads them. BizHawk also has a Reset button, which isn't
    // here, so it can't be used: the core restarts the processor, but a real one only tells the game.
    buttons: &["up", "down", "left", "right", "b1", "b2", "p2 up", "p2 down", "p2 left", "p2 right", "p2 b1", "p2 b2",
        "pause", "power"],
    groups: &[&[("power", 'P'), ("reset", 'r'), ("pause", 'p')],
        &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("b1", '1'), ("b2", '2')],
        &[("p2 up", 'U'), ("p2 down", 'D'), ("p2 left", 'L'), ("p2 right", 'R'), ("p2 b1", '1'), ("p2 b2", '2')]],
    sync_type: GENPLUS_SETTINGS,
    axes: &[],
    ignored: &[],
    required: &["Region", "SMSFMSoundChip"],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[],
};
/// The Game Gear sold outside Japan. It has no Reset button at all.
const GAME_GEAR: Console = Console {
    name: "GG_US",
    platform: "GG",
    buttons: &["up", "down", "left", "right", "b1", "b2", "start", "power"],
    groups: &[&[("power", 'P'), ("reset", 'r')], &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("b1", '1'),
        ("b2", '2'), ("start", 'S')]],
    required: &["ControlTypeRight", "Region", "SMSFMSoundChip"],
    ..MASTER_SYSTEM
};
const GENPLUS_SETTINGS: &str = "BizHawk.Emulation.Cores.Consoles.Sega.gpgx.GPGX+GPGXSyncSettings, BizHawk.Emulation.Cores";

/// With BizHawk's own replacement for the BIOS, as this core can't use another. Reset can't be used: the console has no
/// such button, and the core takes it for Power.
const NEO_GEO_POCKET: Console = Console {
    name: "NGPC",
    platform: "NGP",
    core: "NeoPop",
    // In the order that the console reads them.
    buttons: &["up", "down", "left", "right", "a", "b", "option", "power"],
    groups: &[&[("power", 'P'), ("reset", 'r')], &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'),
        ("option", 'O'), ("a", 'A'), ("b", 'B')]],
    sync_type: NYMA_SETTINGS,
    axes: &[],
    ignored: &[],
    required: &[],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[],
};
const NYMA_SETTINGS: &str = "BizHawk.Emulation.Cores.Waterbox.NymaCore+NymaSyncSettings, BizHawk.Emulation.Cores";

/// The buttons of a pad, in the order that the console reads them. "p2 " and so on comes before the names.
macro_rules! pc_engine_buttons {
    ($($player:literal)*; $($more:literal)*) => { &[$(
        concat!($player, "I"), concat!($player, "II"), concat!($player, "select"), concat!($player, "run"),
        concat!($player, "up"), concat!($player, "right"), concat!($player, "down"), concat!($player, "left"),
    )* "power", $($more),*] };
}
macro_rules! pc_engine_groups {
    ($two:literal $one:literal $($player:literal)*; $($more:tt)*) => { &[&[("power", 'P'), ("reset", 'r'), $($more)*], $(&[
        (concat!($player, "up"), 'U'), (concat!($player, "down"), 'D'), (concat!($player, "left"), 'L'),
        (concat!($player, "right"), 'R'), (concat!($player, "select"), 's'), (concat!($player, "run"), 'R'),
        (concat!($player, "mode: Set 2-button"), 'm'), (concat!($player, "mode: Set 6-button"), 'M'),
        (concat!($player, "IV"), '4'), (concat!($player, "V"), '5'), (concat!($player, "VI"), '6'),
        (concat!($player, "III"), '3'), (concat!($player, "II"), $two), (concat!($player, "I"), $one),
    ]),*] };
}
/// With a multitap and five standard pads, which is BizHawk's default. The pads with more buttons can't be used, and
/// neither can Reset: these consoles have no such button, and the core takes it for Power.
const PC_ENGINE: Console = Console {
    name: "PCE",
    platform: "PCE",
    core: "TurboNyma",
    buttons: pc_engine_buttons!("" "p2 " "p3 " "p4 " "p5 ";),
    groups: pc_engine_groups!('2' '1' "" "p2 " "p3 " "p4 " "p5 ";),
    sync_type: NYMA_SETTINGS,
    axes: &[],
    ignored: &[],
    required: &[],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[],
};

/// With a CD drive, and a System Card that also has the RAM of an Arcade Card. Bits 48-55 are the disc.
const PC_ENGINE_CD: Console = Console {
    name: "PCE_CD",
    platform: "PCECD",
    buttons: pc_engine_buttons!("" "p2 " "p3 " "p4 " "p5 "; "open tray" "close tray"),
    // BizHawk has no letters for these two here.
    groups: pc_engine_groups!('2' '1' "" "p2 " "p3 " "p4 " "p5 "; ("open tray", '!'), ("close tray", '!')),
    axes: &[(0, "Disk Index", Axis::Disc(48))],
    bios: &["PCECD_Firmware_Bios"],
    needs_bios: true,
    ..PC_ENGINE
};

macro_rules! nintendo_64_group {
    ($($player:literal)*) => { &[&[("reset", 'r'), ("power", 'P')], $(&[
        // The first four push the stick all the way. Its axes can do the same, so these can't be used.
        (concat!($player, "stick up"), 'U'), (concat!($player, "stick down"), 'D'), (concat!($player, "stick left"), 'L'),
        (concat!($player, "stick right"), 'R'), (concat!($player, "up"), 'U'), (concat!($player, "down"), 'D'),
        (concat!($player, "left"), 'L'), (concat!($player, "right"), 'R'), (concat!($player, "start"), 'S'),
        (concat!($player, "z"), 'Z'), (concat!($player, "b"), 'B'), (concat!($player, "a"), 'A'),
        (concat!($player, "c up"), 'u'), (concat!($player, "c down"), 'd'), (concat!($player, "c left"), 'l'),
        (concat!($player, "c right"), 'r'), (concat!($player, "l"), 'l'), (concat!($player, "r"), 'r'),
    ]),*] };
}
/// With the Expansion Pak and two pads, the first with an empty Controller Pak.
const NINTENDO_64: Console = Console {
    name: "N64_US",
    platform: "N64",
    core: "Ares64",
    // The first 16 are in the order of the number that games get from a pad, where bits 6 and 7 are no buttons.
    // The second pad's follow without that gap. Bits 32-63 are the sticks.
    buttons: &["c right", "c left", "c down", "c up", "r", "l", "reset", "power", "right", "left", "down", "up", "start", "z",
        "b", "a", "p2 c right", "p2 c left", "p2 c down", "p2 c up", "p2 r", "p2 l", "p2 right", "p2 left", "p2 down", "p2 up",
        "p2 start", "p2 z", "p2 b", "p2 a"],
    groups: nintendo_64_group!("" "p2 "),
    sync_type: "BizHawk.Emulation.Cores.Consoles.Nintendo.Ares64.Ares64+Ares64SyncSettings, BizHawk.Emulation.Cores",
    axes: &[(1, "P1 X Axis", Axis::SignedStick(32)), (1, "P1 Y Axis", Axis::SignedStick(40)),
        (2, "P2 X Axis", Axis::SignedStick(48)), (2, "P2 Y Axis", Axis::SignedStick(56))],
    ignored: &[],
    required: &["CPUEmulation", "P2Controller"],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[("up", "DPad U"), ("down", "DPad D"), ("left", "DPad L"), ("right", "DPad R"), ("stick up", "A Up"),
        ("stick down", "A Down"), ("stick left", "A Left"), ("stick right", "A Right"), ("p2 up", "P2 DPad U"),
        ("p2 down", "P2 DPad D"), ("p2 left", "P2 DPad L"), ("p2 right", "P2 DPad R"), ("p2 stick up", "P2 A Up"),
        ("p2 stick down", "P2 A Down"), ("p2 stick left", "P2 A Left"), ("p2 stick right", "P2 A Right")],
};

/// With a DualShock and a blank memory card.
const PLAYSTATION: Console = Console {
    name: "PSX_US",
    platform: "PSX",
    core: "Nymashock",
    // In the order of the core, and so are the sticks, which are bits 32-63. Bits 24-31 are the disc.
    buttons: &["select", "l3", "r3", "start", "up", "right", "down", "left", "l2", "r2", "l1", "r1", "triangle",
        "circle", "cross", "square", "analog", "reset", "power", "open tray", "close tray"],
    groups: &[&[("power", 'P'), ("reset", 'r'), ("open tray", 'o'), ("close tray", 'c')],
        &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("select", 's'), ("start", 'S'),
            ("triangle", 'T'), ("cross", 'X'), ("square", 'Q'), ("circle", 'O'), ("l1", 'l'), ("l2", 'L'),
            ("r1", 'r'), ("r2", 'R'), ("l3", '<'), ("r3", '>'), ("analog", 'M')]],
    sync_type: NYMA_SETTINGS,
    axes: &[(0, "Disk Index", Axis::Disc(24)), (1, "P1 Left Stick Up / Down", Axis::Stick(56)),
        (1, "P1 Left Stick Left / Right", Axis::Stick(48)), (1, "P1 Right Stick Up / Down", Axis::Stick(40)),
        (1, "P1 Right Stick Left / Right", Axis::Stick(32))],
    ignored: &[],
    required: &[],
    player: "P1 ",
    bios: &["PSX_Firmware_U"],
    needs_bios: true,
    names: &[("up", "D-Pad Up"), ("down", "D-Pad Down"), ("left", "D-Pad Left"), ("right", "D-Pad Right"),
        ("triangle", "△"), ("cross", "X"), ("square", "□"), ("circle", "○"), ("l3", "Left Stick, Button"),
        ("r3", "Right Stick, Button")],
};

/// With a pad in each port, and a cartridge for saving games unless the core knows that the game needs another.
const SATURN: Console = Console {
    name: "SAT_US",
    platform: "SAT",
    core: "Saturnus",
    // Those of each pad are in the order of the 2 bytes that games get, from the lowest bit. Bits 32-39 are the disc.
    buttons: &["b", "c", "a", "start", "up", "down", "left", "right", "l", "z", "y", "x", "r", "p2 b", "p2 c", "p2 a",
        "p2 start", "p2 up", "p2 down", "p2 left", "p2 right", "p2 l", "p2 z", "p2 y", "p2 x", "p2 r", "power", "open tray",
        "close tray"],
    // BizHawk also has places for 10 more pads. What it then has as a 13th player is on the console: Reset, which does
    // nothing there, as BizHawk's buttons for it miss the core's, and what only arcade machines have.
    groups: &[&[("power", 'P'), ("reset", 'r'), ("open tray", '!'), ("close tray", '!')],
        &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("start", 'S'), ("a", 'A'), ("b", 'B'), ("c", 'C'),
            ("x", 'X'), ("y", 'Y'), ("z", 'Z'), ("l", 'l'), ("r", 'r')],
        &[("p2 up", 'U'), ("p2 down", 'D'), ("p2 left", 'L'), ("p2 right", 'R'), ("p2 start", 'S'), ("p2 a", 'A'),
            ("p2 b", 'B'), ("p2 c", 'C'), ("p2 x", 'X'), ("p2 y", 'Y'), ("p2 z", 'Z'), ("p2 l", 'l'), ("p2 r", 'r')],
        &[], &[], &[], &[], &[], &[], &[], &[], &[], &[],
        &[("smpc reset", 's'), ("arcade test", 'T'), ("arcade service", 'V'), ("arcade pause", 'P')]],
    sync_type: NYMA_SETTINGS,
    axes: &[(0, "Disk Index", Axis::Disc(32))],
    ignored: &[],
    required: &[],
    player: "P1 ",
    bios: &["SAT_Firmware_U"],
    needs_bios: true,
    names: &[("smpc reset", "P13 Smpc Reset"), ("arcade test", "P13 St-V Test"), ("arcade service", "P13 St-V Service"),
        ("arcade pause", "P13 St-V Pause")],
};

/// A console with two standard pads, whose RAM starts at zero.
const SUPER_NINTENDO: Console = Console {
    name: "SNES_US",
    platform: "SNES",
    core: "BSNESv115+",
    // In the order that the console reads them.
    buttons: &["b", "y", "select", "start", "up", "down", "left", "right", "a", "x", "l", "r", "p2 b", "p2 y",
        "p2 select", "p2 start", "p2 up", "p2 down", "p2 left", "p2 right", "p2 a", "p2 x", "p2 l", "p2 r", "reset",
        "power"],
    groups: &[&[("reset", 'r'), ("power", 'P')],
        &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("select", 's'), ("start", 'S'),
            ("y", 'Y'), ("b", 'B'), ("x", 'X'), ("a", 'A'), ("l", 'l'), ("r", 'r')],
        &[("p2 up", 'U'), ("p2 down", 'D'), ("p2 left", 'L'), ("p2 right", 'R'), ("p2 select", 's'), ("p2 start", 'S'),
            ("p2 y", 'Y'), ("p2 b", 'B'), ("p2 x", 'X'), ("p2 a", 'A'), ("p2 l", 'l'), ("p2 r", 'r')]],
    sync_type: "BizHawk.Emulation.Cores.Nintendo.BSNES.BsnesCore+SnesSyncSettings, BizHawk.Emulation.Cores",
    axes: &[],
    ignored: &[],
    required: &["RightPort", "Entropy", "RegionOverride", "FastDSP", "FastCoprocessors", "UseRealTime"],
    player: "P1 ",
    bios: &[],
    needs_bios: false,
    names: &[],
};

pub static CONSOLES: [Console; 33] = [
    SAMEBOY,
    // BizHawk's SameBoy says "GB" for this one too, and refuses movies that don't.
    Console { name: "CGB_E", bios: &["GBC_Firmware_World"], ..SAMEBOY },
    Console {
        name: "AGB",
        platform: "GBA",
        core: "mGBA",
        buttons: &["a", "b", "select", "start", "right", "left", "up", "down", "r", "l", "power"],
        groups: &[&[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("start", 'S'), ("select", 's'),
            ("b", 'B'), ("a", 'A'), ("l", 'l'), ("r", 'r'), ("power", 'P')]],
        sync_type: "BizHawk.Emulation.Cores.Nintendo.GBA.MGBAHawk+SyncSettings, BizHawk.Emulation.Cores",
        axes: &[(0, "Tilt X", Axis::Zero), (0, "Tilt Y", Axis::Zero), (0, "Tilt Z", Axis::Zero),
            (0, "Light Sensor", Axis::Zero)],
        ignored: &["SkipBios", "RTCUseRealTime"],
        required: &[],
        player: "",
        bios: &["FirmwareSHA1"],
        needs_bios: true,
        names: &[],
    },
    GENESIS,
    SEGA_CD,
    Console { name: "SCD_JP", bios: &["GEN_Firmware_CD_BIOS_JP"], ..SEGA_CD },
    Console { name: "SCD_EU", bios: &["GEN_Firmware_CD_BIOS_EU"], ..SEGA_CD },
    // With BizHawk's own BIOS and firmware or real ones. Either way, the game starts at once.
    Console {
        name: "NTR",
        platform: "NDS",
        core: "MelonDS",
        // Bits 16-23 and 24-31 are where the touch is. The microphone isn't here, so it can't be used.
        buttons: &["a", "b", "select", "start", "right", "left", "up", "down", "r", "l", "x", "y", "touch", "lidOpen",
            "lidClose", "power"],
        groups: &[&[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("start", 'S'), ("select", 's'),
            ("b", 'B'), ("a", 'A'), ("y", 'Y'), ("x", 'X'), ("l", 'l'), ("r", 'r'), ("lidOpen", 'o'), ("lidClose", 'c'),
            ("touch", 'T'), ("microphone", 'M'), ("power", 'P')]],
        sync_type: "BizHawk.Emulation.Cores.Consoles.Nintendo.NDS.NDS+NDSSyncSettings, BizHawk.Emulation.Cores",
        axes: &[(0, "Touch X", Axis::Touch(16, 255, 128)), (0, "Touch Y", Axis::Touch(24, 191, 96)),
            (0, "Mic Volume", Axis::Unused(100)), (0, "GBA Light Sensor", Axis::Zero)],
        // The last one only decides which thread draws.
        ignored: &["ThreeDeeRenderer", "UseRealTime", "ClearNAND", "FirmwareOverride", "ThreadedRendering"],
        required: &[],
        player: "",
        bios: &["NDS_Firmware_bios9", "NDS_Firmware_bios7", "NDS_Firmware_firmware"],
        needs_bios: false,
        names: &[],
    },
    // The first two only differ in name.
    NINTENDO_64,
    Console { name: "N64_JP", ..NINTENDO_64 },
    Console { name: "N64_EU", ..NINTENDO_64 },
    NEO_GEO_POCKET,
    // The North American console only differs from the Japanese one in a bit that the core doesn't have.
    Console { name: "TG16", ..PC_ENGINE },
    PC_ENGINE,
    // BizHawk has no letters for its buttons, so it writes the name if that is one letter, and ! if not.
    Console { name: "SGX", platform: "SGX", groups: pc_engine_groups!('!' 'I' "" "p2 " "p3 " "p4 " "p5 ";), ..PC_ENGINE },
    Console { name: "TG16_CD", ..PC_ENGINE_CD },
    PC_ENGINE_CD,
    PLAYSTATION,
    Console { name: "PSX_JP", bios: &["PSX_Firmware_J"], ..PLAYSTATION },
    Console { name: "PSX_EU", bios: &["PSX_Firmware_E"], ..PLAYSTATION },
    // A North American console with two standard pads.
    Console {
        name: "NES_US",
        platform: "NES",
        core: "quickerNES",
        buttons: &["a", "b", "select", "start", "up", "down", "left", "right", "p2 a", "p2 b", "p2 select", "p2 start",
            "p2 up", "p2 down", "p2 left", "p2 right", "reset", "power"],
        groups: &[&[("reset", 'r'), ("power", 'P')],
            &[("up", 'U'), ("down", 'D'), ("left", 'L'), ("right", 'R'), ("start", 'S'), ("select", 's'), ("b", 'B'),
                ("a", 'A')],
            &[("p2 up", 'U'), ("p2 down", 'D'), ("p2 left", 'L'), ("p2 right", 'R'), ("p2 start", 'S'),
                ("p2 select", 's'), ("p2 b", 'B'), ("p2 a", 'A')]],
        sync_type: "BizHawk.Emulation.Cores.Consoles.Nintendo.QuickNES.QuickNES+QuickNESSyncSettings, BizHawk.Emulation.Cores",
        axes: &[],
        ignored: &[],
        required: &["Port2"],
        player: "P1 ",
        bios: &[],
        needs_bios: false,
        names: &[],
    },
    SUPER_NINTENDO,
    Console { name: "SNES_EU", ..SUPER_NINTENDO },
    SATURN,
    Console { name: "SAT_JP", bios: &["SAT_Firmware_J"], ..SATURN },
    Console { name: "SAT_EU", ..SATURN },
    MASTER_SYSTEM,
    Console { name: "SMS_JP", ..MASTER_SYSTEM },
    Console { name: "SMS_EU", ..MASTER_SYSTEM },
    GAME_GEAR,
    Console { name: "GG_JP", ..GAME_GEAR },
    Console { name: "WS", ..WONDERSWAN },
    WONDERSWAN,
];

/// BizHawk's name for a button. Most are the same, with capital letters.
fn bizhawk_name(button: &str, names: &[(&str, &str)]) -> String {
    if let Some((_, name)) = names.iter().find(|(ours, _)| *ours == button) {
        return name.to_string();
    }
    button.split(' ').map(|word| word[..1].to_uppercase() + &word[1..]).collect::<Vec<_>>().join(" ")
}

impl Console {
    pub fn get(name: &str) -> Option<&'static Console> {
        CONSOLES.iter().find(|c| c.name == name)
    }

    /// The files that make up `bios`. The DS has three, one after the other: the ARM9's BIOS, the
    /// ARM7's BIOS and the firmware.
    pub fn bios_files<'a>(&self, bios: &'a [u8]) -> Result<Vec<&'a [u8]>> {
        ensure!(!self.bios.is_empty(), "{} has no BIOS file", self.name);
        if self.bios.len() == 1 {
            let size = match self.name {
                "DMG_B" => 0x100,
                "CGB_E" => 0x900,
                "PSX_US" | "PSX_JP" | "PSX_EU" | "SAT_US" | "SAT_JP" | "SAT_EU" => 0x80000,
                "SCD_US" | "SCD_JP" | "SCD_EU" => 0x20000,
                "TG16_CD" | "PCE_CD" => 0x40000,
                _ => bios.len(),
            };
            ensure!(bios.len() == size, "{} needs a BIOS of {size} bytes, not {}", self.name, bios.len());
            return Ok(vec![bios]);
        }
        let sizes = [0x25000, 0x45000, 0x85000];
        ensure!(sizes.contains(&bios.len()),
            "a DS needs its ARM9 BIOS (4 KiB), ARM7 BIOS (16 KiB) and firmware (128, 256 or 512 KiB), in this order");
        Ok(vec![&bios[..0x1000], &bios[0x1000..0x5000], &bios[0x5000..]])
    }

    /// Whether the DS can start its firmware. If not, BizHawk would skip it without saying so.
    pub fn check_bios(&self, bios: Bios) -> Result<()> {
        let files = self.bios_files(bios.files)?;
        if bios.boot_firmware {
            ensure!(files.len() == 3, "only the DS has boot_firmware");
            ensure!(crc32(files[0]) == DS_ARM9_BIOS && crc32(files[1]) == DS_ARM7_BIOS && files[2].len() > 0x20000,
                "boot_firmware needs the original BIOS files, and the firmware of a DS or DS Lite");
        }
        Ok(())
    }

    /// What BizHawk's movies have as the SHA1 of the game, and the number of discs. For discs, it is another
    /// hash, of the first one.
    fn identify(&self, rom: &[u8]) -> Result<(String, usize)> {
        let Some(kind) = self.discs() else {
            return Ok((sha1_upper(rom), 0));
        };
        let discs = disc::open(rom, kind)?;
        Ok((discs[0].bizhawk_hash(), discs.len()))
    }

    /// The kind of disc that its games are on, or None for cartridges.
    pub fn discs(&self) -> Option<Kind> {
        match self.platform {
            "PCECD" => Some(Kind::PcEngine),
            "PSX" => Some(Kind::PlayStation),
            "SAT" => Some(Kind::Saturn),
            _ if self.name.starts_with("SCD_") => Some(Kind::SegaCd),
            _ => None,
        }
    }

    /// Where an input mask has the number of the disc that goes in.
    pub fn disc_shift(&self) -> Option<u32> {
        self.axes.iter().find_map(|(_, _, axis)| if let Axis::Disc(shift) = axis { Some(*shift) } else { None })
    }

    /// Whether the input asks for a disc that there is.
    fn has_disc(&self, mask: u64, discs: usize) -> bool {
        self.disc_shift().is_none_or(|shift| (-1..discs as i64).contains(&i64::from((mask >> shift) as i8)))
    }

    /// The headers that name the BIOS files in a movie, with their hashes.
    fn bios_headers(&self, bios: Option<Bios>) -> Result<Vec<(&'static str, String)>> {
        let Some(bios) = bios else {
            ensure!(!self.needs_bios, "{} movies need the BIOS", self.name);
            return Ok(vec![]);
        };
        Ok(self.bios.iter().copied().zip(self.bios_files(bios.files)?.into_iter().map(sha1_upper)).collect())
    }

    /// The settings that define the machine. The emulators here start with the same values.
    pub fn sync(&self, bios: Option<Bios>) -> Value {
        match self.name {
            "AGB" => json!({
                "SkipBios": false, "RTCUseRealTime": false, "RTCInitialTime": "2010-01-01T00:00:00",
                "SubframeInput": false, "OverrideSaveType": -1, "OverrideRtc": 0, "OverrideRumble": 0,
                "OverrideLightSensor": 0, "OverrideGyro": 0, "OverrideTilt": 0, "OverrideGbPlayerDetect": false,
                "OverrideVbaBugCompat": false, "OverridePokemonRomhackDetect": true}),
            "MD1_US" | "SCD_US" | "SCD_JP" | "SCD_EU" | "SMS_US" | "SMS_JP" | "SMS_EU" | "GG_US" | "GG_JP" => json!({
                "UseSixButton": false, "ControlTypeLeft": 1, "ControlTypeRight": u8::from(self.platform == "SMS"),
                "Region": if self.name.ends_with("JP") { 3 } else if self.name.ends_with("EU") { 2 } else { 1 }, "ForceVDP": 0,
                "LoadBIOS": false, "Overscan": 0, "GGExtra": false, 
                // Only a Japanese Master System has this chip. The Genesis doesn't, whatever this says.
                "SMSFMSoundChip": u8::from(self.platform == "GEN" || self.name == "SMS_JP"), "GenesisFMSoundChip": 0,
                "Filter": 1, "LowPassRange": 0x6666, "LowFreq": 880, "HighFreq": 5000, "LowGain": 1.0,
                "MidGain": 1.0, "HighGain": 1.0, "BackdropColor": 0xFFFF00FFu32, "SpritesAlwaysOnTop": false}),
            "NTR" => json!({
                "ThreeDeeRenderer": 0, "ThreadedRendering": false, "GLScaleFactor": 1, "GLBetterPolygons": false,
                "GLHiResCoordinates": false, "EnableJIT": false, "JITMaxBranchSize": 32, "JITLiteralOptimizations": true,
                "JITBranchOptimizations": true, "InitialTime": "2010-01-01T00:00:00", "UseRealTime": false,
                "UseTouchInterpolation": true, "UseDSi": false, "UseRealBIOS": bios.is_some(), "FullDSiBIOSBoot": false,
                "SkipFirmware": !bios.is_some_and(|b| b.boot_firmware), "FirmwareOverride": true, "ClearNAND": true, "EnableDLDI": false,
                "EnableDSiSDCard": false, "DSiDSPHLE": true, "FirmwareStartUp": 0, "FirmwareUsername": "melonDS",
                "FirmwareLanguage": 1, "FirmwareBirthdayMonth": 11, "FirmwareBirthdayDay": 3,
                "FirmwareFavouriteColour": 2, "FirmwareMessage": "Melons Taste Great!"}),
            "SNES_US" | "SNES_EU" => json!({
                "LeftPort": 1, "RightPort": 1, "LimitAnalogChangeSensitivity": true, "Entropy": 0,
                "RegionOverride": if self.name == "SNES_EU" { 2 } else { 1 },
                "Hotfixes": true, "FastPPU": true, "FastDSP": false, "FastCoprocessors": false, "UseSGB2": true,
                "SatellaviewCartridge": 0, "UseRealTime": false, "InitialTime": "2010-01-01T00:00:00"}),
            // The version of the core that emulates the CPU's caches, and a second pad.
            "N64_US" | "N64_JP" | "N64_EU" => json!({
                "InitialTime": "2010-01-01T00:00:00", "UseRealTime": false, "CPUEmulation": 0, "IPLVersion": 0,
                "P1Controller": 2, "P2Controller": 1, "P3Controller": 0, "P4Controller": 0}),
            // Nothing here differs from BizHawk's defaults, which psx.rs, pce.rs and ngpc.rs have too.
            "PSX_US" | "PSX_JP" | "PSX_EU" | "SAT_US" | "SAT_JP" | "SAT_EU" | "NGPC" | "TG16" | "PCE" | "SGX" | "TG16_CD" | "PCE_CD" => json!({"MednafenValues": {}, "PortDevices": {}}),
            "NES_US" => json!({"Port1": 1, "Port2": 1}),
            "WS" | "WSC" => json!({
                "InitialTime": "2010-01-01T00:00:00", "BirthDate": "1968-05-13T00:00:00", "Color": self.name == "WSC",
                "UseRealTime": false, "Gender": 2, "Language": 0, "BloodType": 4, "Name": "Lady Ashelia"}),
            name => json!({
                "EnableBIOS": bios.is_some(), "ConsoleMode": if name == "DMG_B" { 0x002 } else { 0x205 },
                "UseRealTime": false, "RTCDivisorOffset": 0, "NoJoypadBounce": true}),
        }
    }

    fn sync_with_type(&self, bios: Option<Bios>) -> Map<String, Value> {
        let mut all = Map::new();
        all.insert("$type".into(), self.sync_type.into());
        all.extend(self.sync(bios).as_object().cloned().unwrap_or_default());
        all
    }

    /// The bit of a button in an input mask.
    pub fn bit(&self, button: &str) -> Option<u64> {
        self.buttons.iter().position(|b| *b == button).map(|i| 1 << i)
    }

    /// Where a touch is only counts while there is one.
    fn touches(&self, mask: u64) -> bool {
        self.bit("touch").is_some_and(|touch| mask & touch != 0)
    }

    fn log_key(&self) -> String {
        let mut key = "LogKey:".to_string();
        for (i, group) in self.groups.iter().enumerate() {
            key.push('#');
            for (_, axis, _) in self.axes.iter().filter(|(group, ..)| *group == i) {
                key += &format!("{axis}|");
            }
            for (button, _) in *group {
                key += &format!("{}{}|", if i == 1 { self.player } else { "" }, bizhawk_name(button, self.names));
            }
        }
        key
    }

    fn write_line(&self, mask: u64) -> String {
        let mut line = "|".to_string();
        for (i, group) in self.groups.iter().enumerate() {
            for (_, _, axis) in self.axes.iter().filter(|(group, ..)| *group == i) {
                let value = match *axis {
                    Axis::Zero => 0,
                    Axis::Unused(value) => value.into(),
                    Axis::Disc(shift) => {
                        line += &format!("{:5},", (mask >> shift) as i8);
                        continue;
                    }
                    Axis::SignedStick(shift) => {
                        line += &format!("{:5},", (mask >> shift) as i8);
                        continue;
                    }
                    Axis::Stick(shift) => (mask >> shift & 0xFF) ^ 0x80,
                    Axis::Touch(shift, _, _) if self.touches(mask) => mask >> shift & 0xFF,
                    Axis::Touch(_, _, value) => value.into(),
                };
                line += &format!("{value:5},");
            }
            line.extend(group.iter().map(|(b, letter)| if mask & self.bit(b).unwrap_or(0) != 0 { *letter } else { '.' }));
            line.push('|');
        }
        line
    }

    fn read_line(&self, line: &str) -> Option<u64> {
        let mut rest = line.strip_prefix('|')?;
        let (mut mask, mut place) = (0, 0);
        for (i, group) in self.groups.iter().enumerate() {
            for (_, _, axis) in self.axes.iter().filter(|(group, ..)| *group == i) {
                let (text, after) = rest.split_at_checked(5)?;
                rest = after.strip_prefix(',')?;
                let digits = text.trim_start_matches(' ');
                if let (Axis::Disc(shift), "-1") = (axis, digits) {
                    mask |= 0xFF << shift;
                    continue;
                }
                if let Axis::SignedStick(shift) = axis {
                    let value: i8 = digits.parse().ok().filter(|v: &i8| v.to_string() == digits)?;
                    mask |= u64::from(value as u8) << shift;
                    continue;
                }
                let value: u64 = digits.parse().ok().filter(|_| digits.bytes().all(|b| b.is_ascii_digit()))?;
                match *axis {
                    Axis::Zero if value != 0 => return None,
                    Axis::Stick(_) if value > 255 => return None,
                    Axis::Disc(_) if value > 127 => return None,
                    Axis::Disc(shift) => mask |= value << shift,
                    Axis::Stick(shift) => mask |= (value ^ 0x80) << shift,
                    Axis::Touch(_, most, _) if value > most.into() => return None,
                    Axis::Touch(shift, _, _) => place |= value << shift,
                    _ => {}
                }
            }
            for (button, letter) in *group {
                match rest.chars().next()? {
                    '.' => {}
                    c if c == *letter => mask |= self.bit(button)?,
                    _ => return None,
                }
                rest = &rest[1..]; // It was one of the ASCII characters above.
            }
            rest = rest.strip_prefix('|')?;
        }
        rest.is_empty().then_some(if self.touches(mask) { mask | place } else { mask })
    }
}

pub struct Subtitle {
    pub first: u32,
    pub count: u32,
    pub message: String,
}

fn sha1_upper(data: &[u8]) -> String {
    format!("{:X}", Sha1::digest(data))
}

/// JSON on one line, with spaces, as in the movies that are already published.
fn spaced(value: &Value) -> Result<String> {
    struct Spaced;
    impl Formatter for Spaced {
        fn begin_object_key<W: ?Sized + io::Write>(&mut self, out: &mut W, first: bool) -> io::Result<()> {
            out.write_all(if first { b"" } else { b", " })
        }
        fn begin_object_value<W: ?Sized + io::Write>(&mut self, out: &mut W) -> io::Result<()> {
            out.write_all(b": ")
        }
    }
    let mut out = vec![];
    value.serialize(&mut Serializer::with_formatter(&mut out, Spaced))?;
    Ok(String::from_utf8(out)?)
}

/// Lines as BizHawk reads them.
fn lines(text: &str) -> impl Iterator<Item = &str> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.split('\n').flat_map(|line| line.strip_suffix('\r').unwrap_or(line).split('\r'))
}

/// A movie that starts from power-on, with one input mask per frame.
///
/// `rom` and `bios` are the file contents. Only their hashes go into the movie.
pub fn write_movie(
    inputs: &[u64], rom: &[u8], console: &Console, bios: Option<Bios>, subtitles: &[Subtitle],
) -> Result<Vec<u8>> {
    let (hash, discs) = console.identify(rom)?;
    ensure!(inputs.iter().all(|mask| console.has_disc(*mask, discs)), "there are only {discs} discs, and the first is number 0");
    let mut header = format!(
        "MovieVersion BizHawk v2.0.0\nPlatform {}\nCore {}\nGameName ACE task\nSHA1 {}\nrerecordCount 0\n",
        console.platform, console.core, hash);
    for (key, hash) in console.bios_headers(bios)? {
        header += &format!("{key} {hash}\n");
    }
    for (_, name, axis) in console.axes {
        if let Axis::Touch(shift, most, _) = *axis {
            let good = |mask: &u64| !console.touches(*mask) || mask >> shift & 0xFF <= most.into();
            ensure!(inputs.iter().all(good), "{name} must be at most {most}");
        }
    }
    let mut log = format!("[Input]\n{}\n", console.log_key());
    let mut known: HashMap<u64, String> = HashMap::new();
    for &mask in inputs {
        log += known.entry(mask).or_insert_with(|| console.write_line(mask) + "\n");
    }
    log += "[/Input]\n";
    let mut sorted: Vec<&Subtitle> = subtitles.iter().collect();
    sorted.sort_by_key(|s| (s.first, s.count, &s.message));
    let subtitles: Vec<String> = sorted.iter().map(|s| {
        let message: Vec<&str> = s.message.split_whitespace().collect();
        format!("subtitle {} 0 0 {} FFFFFFFF {}", s.first, s.count, message.join(" "))
    }).collect();
    Ok(zip::write(&[
        ("BizState 1.0", "2\n".into()),
        ("Header.txt", header),
        ("Comments.txt", "\n".into()),
        ("Subtitles.txt", subtitles.join("\n") + "\n"),
        ("SyncSettings.json", spaced(&json!({"o": console.sync_with_type(bios)}))? + "\n"),
        ("Input Log.txt", log),
    ]))
}

/// The movie's subtitles, in order. They never affect the game or the verdict, so unusable ones
/// are skipped.
pub fn read_subtitles(data: &[u8]) -> Vec<Subtitle> {
    let text = zip::read(data, MAX_FILES).ok()
        .and_then(|files| files.iter().find(|f| f.name == "Subtitles.txt")?.unpack(1 << 16).ok());
    let mut found: Vec<Subtitle> = lines(&String::from_utf8_lossy(&text.unwrap_or_default())).filter_map(|line| {
        let mut parts = line.trim().splitn(7, ' ');
        let number = |text: &str| {
            (text.len() <= 9 && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
        };
        let mut next = || parts.next();
        (next()?.trim_start_matches('\u{feff}') == "subtitle").then_some(())?;
        let first = number(next()?)?;
        for _ in 0..2 {
            let place = next()?;
            number(place.strip_prefix('-').unwrap_or(place))?;
        }
        let count = number(next()?)?;
        let color = next()?;
        ((1..=8).contains(&color.len()) && color.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())?;
        let message = next()?.trim();
        (1..=200).contains(&message.chars().count()).then(|| Subtitle { first, count, message: message.into() })
    }).take(MAX_SUBTITLES).collect();
    found.sort_by(|a, b| (a.first, a.count, &a.message).cmp(&(b.first, b.count, &b.message)));
    found
}

/// The same value, however its number is written.
fn same(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

/// Check a movie against a task's machine and return its input masks.
pub fn read_movie(data: &[u8], rom: &[u8], console: &Console, max_frames: usize, bios: Option<Bios>) -> Result<Vec<u64>> {
    let files = zip::read(data, MAX_FILES).map_err(|e| anyhow!("not a readable .bk2: {e}"))?;
    let lump = |name: &str| -> Result<String> {
        let file = files.iter().find(|f| f.name == name).with_context(|| format!("missing '{name}'"))?;
        let data = file.unpack(MAX_LUMP).map_err(|e| anyhow!("'{name}' is not readable: {e}"))?;
        let text = String::from_utf8(data).map_err(|_| anyhow!("'{name}' is not UTF-8"))?;
        Ok(text.strip_prefix('\u{feff}').map(Into::into).unwrap_or(text))
    };
    let (header_text, sync_text, log) = (lump("Header.txt")?, lump("SyncSettings.json")?, lump("Input Log.txt")?);

    let mut header = HashMap::new();
    for line in lines(&header_text) {
        let (key, value) = line.split_once(' ').unwrap_or((line, ""));
        ensure!(header.insert(key, value.trim()).is_none(), "duplicate header '{key}'");
    }
    let get = |key: &str| header.get(key).copied().unwrap_or("");
    for key in ["StartsFromSavestate", "StartsFromSaveRam"] {
        ensure!(header.get(key).is_none_or(|v| v.eq_ignore_ascii_case("false")),
            "movie must start from power-on, without save data");
    }
    ensure!(get("Core") == console.core, "movie must use the {} core", console.core);
    let (hash, discs) = console.identify(rom)?;
    ensure!(get("SHA1").eq_ignore_ascii_case(&hash), "movie was made for a different ROM");
    for (key, hash) in console.bios_headers(bios)? {
        ensure!(get(key).eq_ignore_ascii_case(&hash),
            "movie was made with a different BIOS, or does not name it");
    }

    let expected = console.sync_with_type(bios);
    let sync: Value = serde_json::from_str(&sync_text).map_err(|_| anyhow!("unreadable sync settings"))?;
    let sync = sync["o"].as_object().context("unreadable sync settings")?;
    let matches = sync.iter().all(|(key, value)| {
        console.ignored.contains(&key.as_str()) || expected.get(key).is_some_and(|e| same(e, value))
    });
    ensure!(matches && sync.contains_key("$type"), "sync settings do not match the task's machine");
    // BizHawk's default is its own BIOS, and to skip the firmware.
    let setting = if console.name == "NTR" { "UseRealBIOS" } else { "EnableBIOS" };
    let real_bios = (bios.is_some() && !console.needs_bios).then_some(setting);
    let boot = bios.is_some_and(|b| b.boot_firmware).then_some("SkipFirmware");
    let missing: Vec<&str> =
        console.required.iter().copied().chain(real_bios).chain(boot).filter(|k| !sync.contains_key(*k)).collect();
    ensure!(missing.is_empty(), "sync settings must state {}", missing.join(", "));

    let (key, mut seen_key) = (console.log_key(), false);
    let (mut inputs, mut known) = (vec![], HashMap::new());
    for line in lines(&log) {
        if let Some(&mask) = known.get(line) {
            inputs.push(mask);
        } else if line == key && !seen_key {
            seen_key = true;
        } else if let Some(mask) = console.read_line(line).filter(|mask| seen_key && console.has_disc(*mask, discs)) {
            known.insert(line, mask);
            inputs.push(mask);
        } else if !["", "[Input]", "[/Input]"].contains(&line) {
            bail!("unexpected input log line: {:?}", line.chars().take(80).collect::<String>());
        }
        ensure!(inputs.len() <= max_frames, "movie is longer than {max_frames} frames");
    }
    Ok(inputs)
}
