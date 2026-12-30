//! The side panel: what game this is, the time, and what is happening.

use std::{collections::HashMap, ops::Range, path::{Path, PathBuf}};

use anyhow::{Context, Result, bail};

use super::canvas::{Anchor, Canvas, Color, Face, Fonts, Picture, SCALE};
use crate::{bk2::{ACE_START, PAYLOAD_ENTRY, Subtitle}, grade::SETTLE_FRAMES, video::platform};

pub const WIDTH: usize = 1280;
pub const HEIGHT: usize = 720;
pub const GAME_WIDTH: usize = 800;
const PAD: usize = GAME_WIDTH + 32;
const PANEL: usize = WIDTH - PAD - 32; // Usable width.
const LOWER: usize = 452; // Where the recent inputs or the payload go.
const HISTORY: usize = 4;
/// Frames the payload may take to run after the last of it went in.
const GRACE: usize = 120;
/// How long the payload stays on screen after it runs, in nanoseconds.
const LINGER: u64 = 5_000_000_000;
const HOUR: u64 = 3_600_000_000_000;
/// The strip below this belongs to the channel's branding.
const BRAND_TOP: usize = HEIGHT - 130;

pub const BG: Color = [18, 18, 24];
const FG: Color = [235, 235, 240];
const DIM: Color = [120, 120, 135];
const IDLE: Color = [48, 48, 60];
const PRESSED: Color = [255, 196, 61];
const GOOD: Color = [84, 214, 122];
const BAD: Color = [240, 96, 96];

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Rect,
    Round,
    Pill,
}
use Shape::{Pill, Rect, Round};

/// A button's name, shape, position and size relative to the pad, and its two labels.
type Button = (&'static str, Shape, [usize; 4], &'static str, &'static str);

const CROSS: [Button; 4] = [
    ("right", Rect, [88, 48, 36, 36], "▶", "▶"), ("left", Rect, [16, 48, 36, 36], "◀", "◀"),
    ("up", Rect, [52, 12, 36, 36], "▲", "▲"), ("down", Rect, [52, 84, 36, 36], "▼", "▼"),
];
const NINTENDO: [Button; 6] = [
    ("a", Round, [348, 24, 56, 56], "A", "A"), ("b", Round, [280, 60, 56, 56], "B", "B"),
    ("select", Pill, [144, 104, 56, 20], "SEL", "s"), ("start", Pill, [210, 104, 56, 20], "STA", "S"),
    ("l", Pill, [144, 12, 56, 20], "L", "L"), ("r", Pill, [210, 12, 56, 20], "R", "R"),
];
/// The last two are only there with a CD drive.
const GENESIS: [Button; 6] = [
    ("a", Round, [236, 68, 52, 52], "A", "A"), ("b", Round, [300, 52, 52, 52], "B", "B"),
    ("c", Round, [364, 36, 52, 52], "C", "C"), ("start", Pill, [270, 12, 64, 20], "START", "S"),
    ("previous disk", Pill, [144, 134, 70, 18], "DISC -", "disc-"), ("next disk", Pill, [224, 134, 70, 18], "DISC +", "disc+"),
];
/// The last two are only there with a CD drive.
const PC_ENGINE: [Button; 6] = [
    ("II", Round, [268, 48, 56, 56], "II", "2"), ("I", Round, [344, 48, 56, 56], "I", "1"),
    ("select", Pill, [144, 104, 56, 20], "SEL", "s"), ("run", Pill, [210, 104, 56, 20], "RUN", "R"),
    ("open tray", Pill, [144, 134, 56, 18], "OPEN", "open"), (CLOSE, Pill, [210, 134, 56, 18], "SHUT", "disc"),
];
const NEO_GEO_POCKET: [Button; 3] = [
    ("a", Round, [272, 72, 52, 52], "A", "A"), ("b", Round, [344, 48, 52, 52], "B", "B"),
    ("option", Pill, [316, 10, 80, 20], "OPTION", "O"),
];
const MASTER_SYSTEM: [Button; 3] = [
    ("b1", Round, [268, 48, 56, 56], "1", "1"), ("b2", Round, [344, 48, 56, 56], "2", "2"),
    ("pause", Pill, [168, 104, 64, 20], "PAUSE", "P"),
];
const GAME_GEAR: [Button; 3] = [
    ("b1", Round, [272, 72, 52, 52], "1", "1"), ("b2", Round, [344, 48, 52, 52], "2", "2"),
    ("start", Pill, [324, 10, 72, 20], "START", "S"),
];
const SATURN: [Button; 11] = [
    ("a", Round, [270, 84, 40, 40], "A", "A"), ("b", Round, [318, 72, 40, 40], "B", "B"), ("c", Round, [366, 60, 40, 40], "C", "C"),
    ("x", Round, [266, 44, 32, 32], "X", "X"), ("y", Round, [308, 32, 32, 32], "Y", "Y"), ("z", Round, [350, 20, 32, 32], "Z", "Z"),
    ("l", Pill, [144, 12, 56, 20], "L", "L"), ("r", Pill, [210, 12, 56, 20], "R", "R"), ("start", Pill, [177, 104, 56, 20], "START", "S"),
    ("open tray", Pill, [144, 134, 56, 18], "OPEN", "open"), (CLOSE, Pill, [210, 134, 56, 18], "SHUT", "disc"),
];
const SATURN_PAIR: [Button; 28] = [
    ("right", Rect, [44, 54, 22, 22], "▶", "▶"), ("left", Rect, [0, 54, 22, 22], "◀", "◀"),
    ("up", Rect, [22, 32, 22, 22], "▲", "▲"), ("down", Rect, [22, 76, 22, 22], "▼", "▼"),
    ("a", Round, [88, 74, 30, 30], "A", "A"), ("b", Round, [122, 66, 30, 30], "B", "B"), ("c", Round, [156, 58, 30, 30], "C", "C"),
    ("x", Round, [86, 44, 24, 24], "X", "X"), ("y", Round, [116, 36, 24, 24], "Y", "Y"), ("z", Round, [146, 28, 24, 24], "Z", "Z"),
    ("l", Pill, [0, 108, 40, 16], "L", "L"), ("r", Pill, [46, 108, 40, 16], "R", "R"), ("start", Pill, [100, 110, 50, 16], "STA", "S"),
    ("p2 right", Rect, [268, 54, 22, 22], "▶", "2:▶"), ("p2 left", Rect, [224, 54, 22, 22], "◀", "2:◀"),
    ("p2 up", Rect, [246, 32, 22, 22], "▲", "2:▲"), ("p2 down", Rect, [246, 76, 22, 22], "▼", "2:▼"),
    ("p2 a", Round, [312, 74, 30, 30], "A", "2:A"), ("p2 b", Round, [346, 66, 30, 30], "B", "2:B"), ("p2 c", Round, [380, 58, 30, 30], "C", "2:C"),
    ("p2 x", Round, [310, 44, 24, 24], "X", "2:X"), ("p2 y", Round, [340, 36, 24, 24], "Y", "2:Y"), ("p2 z", Round, [370, 28, 24, 24], "Z", "2:Z"),
    ("p2 l", Pill, [224, 108, 40, 16], "L", "2:L"), ("p2 r", Pill, [270, 108, 40, 16], "R", "2:R"), ("p2 start", Pill, [324, 110, 50, 16], "STA", "2:S"),
    ("open tray", Pill, [144, 134, 56, 18], "OPEN", "open"), (CLOSE, Pill, [210, 134, 56, 18], "SHUT", "disc"),
];
const SNES: [Button; 8] = [
    ("a", Round, [366, 48, 40, 40], "A", "A"), ("b", Round, [326, 84, 40, 40], "B", "B"),
    ("x", Round, [326, 12, 40, 40], "X", "X"), ("y", Round, [286, 48, 40, 40], "Y", "Y"),
    ("select", Pill, [144, 104, 56, 20], "SEL", "s"), ("start", Pill, [210, 104, 56, 20], "STA", "S"),
    ("l", Pill, [144, 12, 56, 20], "L", "L"), ("r", Pill, [210, 12, 56, 20], "R", "R"),
];

/// The touch screen is a small copy of itself, which shows where the touch is.
const DS: [Button; 11] = [
    ("a", Round, [366, 48, 40, 40], "A", "A"), ("b", Round, [326, 84, 40, 40], "B", "B"),
    ("x", Round, [326, 12, 40, 40], "X", "X"), ("y", Round, [286, 48, 40, 40], "Y", "Y"),
    ("select", Pill, [144, 104, 56, 20], "SEL", "s"), ("start", Pill, [210, 104, 56, 20], "STA", "S"),
    ("l", Pill, [144, 12, 56, 20], "L", "L"), ("r", Pill, [210, 12, 56, 20], "R", "R"),
    ("touch", Rect, [169, 41, 72, 54], "", "T"),
    ("lidOpen", Pill, [144, 134, 56, 18], "OPEN", "o"), ("lidClose", Pill, [210, 134, 56, 18], "SHUT", "c"),
];

/// L3 and R3 are the sticks, each with a dot that shows where it is.
const PLAYSTATION: [Button; 15] = [
    ("circle", Round, [366, 48, 40, 40], "○", "○"), ("cross", Round, [326, 84, 40, 40], "✕", "✕"),
    ("triangle", Round, [326, 12, 40, 40], "△", "△"), ("square", Round, [286, 48, 40, 40], "□", "□"),
    ("l1", Pill, [144, 12, 56, 20], "L1", "L1"), ("r1", Pill, [210, 12, 56, 20], "R1", "R1"),
    ("l2", Pill, [144, 36, 56, 20], "L2", "L2"), ("r2", Pill, [210, 36, 56, 20], "R2", "R2"),
    ("l3", Round, [153, 61, 38, 38], "", "L3"), ("r3", Round, [219, 61, 38, 38], "", "R3"),
    ("select", Pill, [144, 104, 56, 20], "SEL", "s"), ("start", Pill, [210, 104, 56, 20], "STA", "S"),
    ("analog", Pill, [296, 134, 100, 18], "ANALOG", "m"),
    ("open tray", Pill, [144, 134, 56, 18], "OPEN", "open"), (CLOSE, Pill, [210, 134, 56, 18], "SHUT", "disc"),
];

/// Puts in the disc that a byte of the input mask names. That byte means nothing without it.
const CLOSE: &str = "close tray";

/// The number of the disc that goes in, counted from 1, or "-" for none.
fn disc(mask: u64, shift: Option<u32>) -> String {
    match (mask >> shift.unwrap_or(0)) as i8 {
        -1 => "-".into(),
        n => (i32::from(n) + 1).to_string(),
    }
}

/// An analog stick, and where its two bytes are in an input mask.
struct Stick {
    /// The button that it is part of. On the Nintendo 64 it is none, and has a name of its own.
    button: &'static str,
    label: &'static str,
    across: u32,
    down: u32,
    /// Whether it counts from the middle, with up as positive. Others count from the top left.
    centred: bool,
}
const STICKS: [Stick; 4] = [
    Stick { button: "l3", label: "LS", across: 48, down: 56, centred: false },
    Stick { button: "r3", label: "RS", across: 32, down: 40, centred: false },
    Stick { button: "stick", label: "", across: 32, down: 40, centred: true },
    Stick { button: "p2 stick", label: "2:", across: 48, down: 56, centred: true },
];

impl Stick {
    fn of(button: &str) -> Option<&'static Stick> {
        STICKS.iter().find(|s| s.button == button)
    }
    fn moved(&self, mask: u64) -> bool {
        (mask >> self.across | mask >> self.down) & 0xFF != 0
    }
    /// Across and down, from 0 to 255.
    fn place(&self, mask: u64) -> (usize, usize) {
        let [across, down] = [self.across, self.down].map(|shift| ((mask >> shift & 0xFF) ^ 0x80) as usize);
        (across, if self.centred { 255 - down } else { down })
    }
    /// As the game counts.
    fn text(&self, mask: u64) -> String {
        let [across, down] = [self.across, self.down].map(|shift| (mask >> shift) as i8);
        let from = if self.centred { 0 } else { 128 };
        format!("{}{},{}", self.label, i32::from(across) + from, i32::from(down) + from)
    }
}

const NINTENDO_64: [Button; 15] = [
    ("right", Rect, [88, 48, 36, 36], "▶", "▶"), ("left", Rect, [16, 48, 36, 36], "◀", "◀"),
    ("up", Rect, [52, 12, 36, 36], "▲", "▲"), ("down", Rect, [52, 84, 36, 36], "▼", "▼"),
    ("a", Round, [318, 102, 40, 40], "A", "A"), ("b", Round, [280, 66, 40, 40], "B", "B"), ("z", Pill, [177, 36, 56, 20], "Z", "Z"),
    ("start", Pill, [177, 124, 56, 20], "STA", "S"), ("l", Pill, [144, 12, 56, 20], "L", "L"), ("r", Pill, [210, 12, 56, 20], "R", "R"),
    ("c up", Round, [354, 8, 28, 28], "▲", "C▲"), ("c left", Round, [326, 34, 28, 28], "◀", "C◀"),
    ("c right", Round, [382, 34, 28, 28], "▶", "C▶"), ("c down", Round, [354, 60, 28, 28], "▼", "C▼"),
    ("stick", Round, [180, 64, 50, 50], "", ""),
];
macro_rules! nintendo_64_pair {
    ($($player:literal $number:literal $left:expr;)*) => { [$(
        (concat!($player, "right"), Rect, [$left + 44, 42, 22, 22], "▶", concat!($number, "▶")),
        (concat!($player, "left"), Rect, [$left, 42, 22, 22], "◀", concat!($number, "◀")),
        (concat!($player, "up"), Rect, [$left + 22, 20, 22, 22], "▲", concat!($number, "▲")),
        (concat!($player, "down"), Rect, [$left + 22, 64, 22, 22], "▼", concat!($number, "▼")),
        (concat!($player, "a"), Round, [$left + 154, 98, 30, 30], "A", concat!($number, "A")),
        (concat!($player, "b"), Round, [$left + 124, 78, 30, 30], "B", concat!($number, "B")),
        (concat!($player, "z"), Pill, [$left + 34, 98, 30, 16], "Z", concat!($number, "Z")),
        (concat!($player, "start"), Pill, [$left + 74, 74, 44, 16], "STA", concat!($number, "S")),
        (concat!($player, "l"), Pill, [$left, 98, 30, 16], "L", concat!($number, "L")),
        (concat!($player, "r"), Pill, [$left + 68, 98, 30, 16], "R", concat!($number, "R")),
        (concat!($player, "c up"), Round, [$left + 146, 18, 20, 20], "▲", concat!($number, "C▲")),
        (concat!($player, "c left"), Round, [$left + 126, 38, 20, 20], "◀", concat!($number, "C◀")),
        (concat!($player, "c right"), Round, [$left + 166, 38, 20, 20], "▶", concat!($number, "C▶")),
        (concat!($player, "c down"), Round, [$left + 146, 58, 20, 20], "▼", concat!($number, "C▼")),
        (concat!($player, "stick"), Round, [$left + 74, 22, 44, 44], "", ""),
    )*] };
}
const NINTENDO_64_PAIR: [Button; 30] = nintendo_64_pair! { "" "" 0; "p2 " "2:" 224; };

/// Two pads, for games where the second player takes part.
const NES_PAIR: [Button; 16] = [
    ("right", Rect, [52, 50, 26, 26], "▶", "▶"), ("left", Rect, [0, 50, 26, 26], "◀", "◀"),
    ("up", Rect, [26, 24, 26, 26], "▲", "▲"), ("down", Rect, [26, 76, 26, 26], "▼", "▼"),
    ("a", Round, [156, 44, 36, 36], "A", "A"), ("b", Round, [112, 52, 36, 36], "B", "B"),
    ("select", Pill, [84, 98, 44, 18], "SEL", "s"), ("start", Pill, [134, 98, 44, 18], "STA", "S"),
    ("p2 right", Rect, [276, 50, 26, 26], "▶", "▶"), ("p2 left", Rect, [224, 50, 26, 26], "◀", "◀"),
    ("p2 up", Rect, [250, 24, 26, 26], "▲", "▲"), ("p2 down", Rect, [250, 76, 26, 26], "▼", "▼"),
    ("p2 a", Round, [380, 44, 36, 36], "A", "A"), ("p2 b", Round, [336, 52, 36, 36], "B", "B"),
    ("p2 select", Pill, [308, 98, 44, 18], "SEL", "s"), ("p2 start", Pill, [358, 98, 44, 18], "STA", "S"),
];
const SNES_PAIR: [Button; 24] = [
    ("right", Rect, [52, 50, 26, 26], "▶", "▶"),
    ("left", Rect, [0, 50, 26, 26], "◀", "◀"),
    ("up", Rect, [26, 24, 26, 26], "▲", "▲"),
    ("down", Rect, [26, 76, 26, 26], "▼", "▼"),
    ("a", Round, [166, 48, 28, 28], "A", "A"),
    ("b", Round, [138, 72, 28, 28], "B", "B"),
    ("x", Round, [138, 24, 28, 28], "X", "X"),
    ("y", Round, [110, 48, 28, 28], "Y", "Y"),
    ("select", Pill, [84, 104, 40, 16], "SEL", "s"),
    ("start", Pill, [128, 104, 40, 16], "STA", "S"),
    ("l", Pill, [84, 8, 40, 14], "L", "L"),
    ("r", Pill, [128, 8, 40, 14], "R", "R"),
    ("p2 right", Rect, [276, 50, 26, 26], "▶", "▶"),
    ("p2 left", Rect, [224, 50, 26, 26], "◀", "◀"),
    ("p2 up", Rect, [250, 24, 26, 26], "▲", "▲"),
    ("p2 down", Rect, [250, 76, 26, 26], "▼", "▼"),
    ("p2 a", Round, [390, 48, 28, 28], "A", "A"),
    ("p2 b", Round, [362, 72, 28, 28], "B", "B"),
    ("p2 x", Round, [362, 24, 28, 28], "X", "X"),
    ("p2 y", Round, [334, 48, 28, 28], "Y", "Y"),
    ("p2 select", Pill, [308, 104, 40, 16], "SEL", "s"),
    ("p2 start", Pill, [352, 104, 40, 16], "STA", "S"),
    ("p2 l", Pill, [308, 8, 40, 14], "L", "L"),
    ("p2 r", Pill, [352, 8, 40, 14], "R", "R"),
];

const PC_ENGINE_PAIR: [Button; 18] = [
    ("right", Rect, [52, 50, 26, 26], "▶", "▶"), ("left", Rect, [0, 50, 26, 26], "◀", "◀"),
    ("up", Rect, [26, 24, 26, 26], "▲", "▲"), ("down", Rect, [26, 76, 26, 26], "▼", "▼"),
    ("II", Round, [108, 46, 36, 36], "II", "2"), ("I", Round, [152, 46, 36, 36], "I", "1"),
    ("select", Pill, [84, 98, 44, 18], "SEL", "s"), ("run", Pill, [134, 98, 44, 18], "RUN", "R"),
    ("p2 right", Rect, [276, 50, 26, 26], "▶", "▶"), ("p2 left", Rect, [224, 50, 26, 26], "◀", "◀"),
    ("p2 up", Rect, [250, 24, 26, 26], "▲", "▲"), ("p2 down", Rect, [250, 76, 26, 26], "▼", "▼"),
    ("p2 II", Round, [332, 46, 36, 36], "II", "2"), ("p2 I", Round, [376, 46, 36, 36], "I", "1"),
    ("p2 select", Pill, [308, 98, 44, 18], "SEL", "s"), ("p2 run", Pill, [358, 98, 44, 18], "RUN", "R"),
    ("open tray", Pill, [144, 134, 56, 18], "OPEN", "open"), (CLOSE, Pill, [210, 134, 56, 18], "SHUT", "disc"),
];
/// From one of five pads to the next.
const PAD_STEP: usize = 88;
macro_rules! pc_engine_five {
    ($($player:literal $number:literal $left:expr;)*) => { [$(
        (concat!($player, "right"), Rect, [$left + 40, 42, 20, 20], "▶", concat!($number, "▶")),
        (concat!($player, "left"), Rect, [$left, 42, 20, 20], "◀", concat!($number, "◀")),
        (concat!($player, "up"), Rect, [$left + 20, 22, 20, 20], "▲", concat!($number, "▲")),
        (concat!($player, "down"), Rect, [$left + 20, 62, 20, 20], "▼", concat!($number, "▼")),
        (concat!($player, "II"), Round, [$left + 2, 90, 26, 26], "II", concat!($number, "-2")),
        (concat!($player, "I"), Round, [$left + 34, 90, 26, 26], "I", concat!($number, "-1")),
        (concat!($player, "select"), Pill, [$left, 124, 28, 16], "SEL", concat!($number, "s")),
        (concat!($player, "run"), Pill, [$left + 32, 124, 28, 16], "RUN", concat!($number, "R")),
    )*] };
}
const PC_ENGINE_FIVE: [Button; 40] = pc_engine_five! {
    "" "1" 0; "p2 " "2" PAD_STEP; "p3 " "3" 2 * PAD_STEP; "p4 " "4" 3 * PAD_STEP; "p5 " "5" 4 * PAD_STEP;
};

/// Pause is on the console, so there is only one.
const MASTER_SYSTEM_PAIR: [Button; 13] = [
    ("right", Rect, [52, 50, 26, 26], "▶", "▶"), ("left", Rect, [0, 50, 26, 26], "◀", "◀"),
    ("up", Rect, [26, 24, 26, 26], "▲", "▲"), ("down", Rect, [26, 76, 26, 26], "▼", "▼"),
    ("b1", Round, [108, 46, 36, 36], "1", "1"), ("b2", Round, [152, 46, 36, 36], "2", "2"),
    ("p2 right", Rect, [276, 50, 26, 26], "▶", "▶"), ("p2 left", Rect, [224, 50, 26, 26], "◀", "◀"),
    ("p2 up", Rect, [250, 24, 26, 26], "▲", "▲"), ("p2 down", Rect, [250, 76, 26, 26], "▼", "▼"),
    ("p2 b1", Round, [332, 46, 36, 36], "1", "1"), ("p2 b2", Round, [376, 46, 36, 36], "2", "2"),
    ("pause", Pill, [174, 112, 64, 18], "PAUSE", "P"),
];

/// Both pads are on the left of the console, one above the other.
const WONDERSWAN: [Button; 11] = [
    ("y1", Rect, [48, 0, 24, 24], "Y1", "Y1"), ("y2", Rect, [72, 24, 24, 24], "Y2", "Y2"),
    ("y3", Rect, [48, 48, 24, 24], "Y3", "Y3"), ("y4", Rect, [24, 24, 24, 24], "Y4", "Y4"),
    ("x1", Rect, [48, 78, 24, 24], "X1", "X1"), ("x2", Rect, [72, 102, 24, 24], "X2", "X2"),
    ("x3", Rect, [48, 126, 24, 24], "X3", "X3"), ("x4", Rect, [24, 102, 24, 24], "X4", "X4"),
    ("b", Round, [276, 64, 52, 52], "B", "B"), ("a", Round, [344, 36, 52, 52], "A", "A"),
    ("start", Pill, [150, 126, 72, 20], "START", "S"),
];
/// The same with the console upright: turned to the left, so that the pads are next to each other at the bottom.
const WONDERSWAN_UPRIGHT: [Button; 11] = [
    ("p2 y1", Rect, [24, 100, 24, 24], "Y1", "Y1"), ("p2 y2", Rect, [48, 76, 24, 24], "Y2", "Y2"),
    ("p2 y3", Rect, [72, 100, 24, 24], "Y3", "Y3"), ("p2 y4", Rect, [48, 124, 24, 24], "Y4", "Y4"),
    ("p2 x1", Rect, [134, 100, 24, 24], "X1", "X1"), ("p2 x2", Rect, [158, 76, 24, 24], "X2", "X2"),
    ("p2 x3", Rect, [182, 100, 24, 24], "X3", "X3"), ("p2 x4", Rect, [158, 124, 24, 24], "X4", "X4"),
    ("p2 a", Round, [276, 4, 52, 52], "A", "A"), ("p2 b", Round, [344, 32, 52, 52], "B", "B"),
    ("p2 start", Pill, [300, 126, 72, 20], "START", "S"),
];

/// Where a line of text goes, the text, its font and its color.
type Line = (usize, String, (Face, usize), Color);

pub struct Payload {
    pub code: Vec<u8>,
    pub addr: u32,
    /// The grader's verdict on the result, if there is one.
    pub correct: Option<bool>,
}

pub fn clock(ns: u64) -> String {
    let ms = ns / 1_000_000;
    let (hours, minutes) = (ms / 3_600_000, ms / 60_000 % 60);
    let start = if hours > 0 { format!("{hours}:{minutes:02}") } else { minutes.to_string() };
    format!("{start}:{:02}.{:03}", ms / 1000 % 60, ms % 1000)
}

/// When the movie says something happens: its first frame, and for how many. The first of each kind counts.
pub fn mark(subtitles: &[Subtitle], message: &str) -> Option<(usize, usize)> {
    subtitles.iter().find(|s| s.message == message).map(|s| (s.first as usize, s.count as usize))
}

/// What the panel says about the game. It never changes.
pub struct Game<'a> {
    pub title: &'a str,
    pub system: &'a str,
    pub region: Option<&'a str>,
    pub revision: Option<&'a str>,
    /// Bit n of an input mask is `buttons[n]`.
    pub buttons: &'a [&'a str],
    /// Where an input mask has the number of the disc that goes in, if the game is on discs.
    pub disc: Option<u32>,
    pub by: Option<&'a str>,
}

/// One frame, as the console was after it.
pub struct Moment<'a> {
    pub index: usize,
    pub nanoseconds: u64,
    /// When the payload first ran.
    pub executed_at: Option<u64>,
    /// What the payload's memory holds.
    pub memory: &'a [u8],
    /// What it held before the payload went in.
    pub before: Option<&'a [u8]>,
}

pub struct Overlay<'a> {
    fonts: Fonts,
    brand: Option<Picture>,
    payload: Option<&'a Payload>,
    inputs: &'a [u64],
    subtitles: &'a [Subtitle],
    heading: Vec<Line>,
    /// With their bits of the input mask.
    buttons: Vec<(u64, Button)>,
    disc: Option<u32>,
    /// The last few distinct inputs and how long each lasted, oldest first.
    history: Vec<(u64, usize)>,
    status_lines: HashMap<String, (usize, Vec<String>)>,
}

impl<'a> Overlay<'a> {
    pub fn new(game: &Game, payload: Option<&'a Payload>, inputs: &'a [u64], subtitles: &'a [Subtitle], start: usize) -> Result<Self> {
        let folder = std::env::var_os("ACEKIT_FONTS")
            .context("ACEKIT_FONTS is not set: use `nix run .#grader -- render`")?;
        let brand = std::env::var_os("ACEKIT_BRANDING").map(PathBuf::from).map(|folder| {
            let path = folder.join(format!("{}.png", game.system));
            Picture::load(&if path.exists() { path } else { folder.join("default.png") })
        }).transpose()?;
        let second = (0..).zip(game.buttons).filter(|(_, b)| b.starts_with("p2 ")).fold(0, |all, (i, _)| all | 1 << i);
        let stick = if game.system == "n64" { 0xFFFF << 48 } else { 0 }; // The second player's.
        let two = inputs.iter().any(|mask| mask & (second | stick) != 0);
        let more = (0..).zip(game.buttons).filter(|(_, b)| ["p3 ", "p4 ", "p5 "].iter().any(|p| b.starts_with(p))).fold(0, |all, (i, _)| all | 1 << i);
        let five = inputs.iter().any(|mask| mask & more != 0);
        let one = CROSS.iter().chain(match game.system {
            "genesis" | "segacd" => &GENESIS[..],
            "nds" => &DS,
            "psx" => &PLAYSTATION,
            "saturn" => &SATURN,
            "sms" => &MASTER_SYSTEM,
            "pce" | "pcecd" | "tg16" | "sgx" => &PC_ENGINE,
            "ngpc" => &NEO_GEO_POCKET,
            "gg" => &GAME_GEAR,
            "snes" => &SNES,
            _ => &NINTENDO,
        });
        let all: Vec<&Button> = match (two, game.system) {
            (false, "wonderswan" | "wsc") => WONDERSWAN.iter().collect(),
            (true, "wonderswan" | "wsc") => WONDERSWAN_UPRIGHT.iter().collect(),
            (_, "pce" | "pcecd" | "tg16" | "sgx") if five => PC_ENGINE_FIVE.iter().collect(),
            (true, "pce" | "pcecd" | "tg16" | "sgx") => PC_ENGINE_PAIR.iter().collect(),
            (false, "n64") => NINTENDO_64.iter().collect(),
            (true, "n64") => NINTENDO_64_PAIR.iter().collect(),
            (true, "saturn") => SATURN_PAIR.iter().collect(),
            (true, "sms") => MASTER_SYSTEM_PAIR.iter().collect(),
            (true, "snes") => SNES_PAIR.iter().collect(),
            (true, _) => NES_PAIR.iter().collect(),
            _ => one.collect(),
        };
        let buttons = all.into_iter().filter_map(|b| {
            let bit = game.buttons.iter().position(|n| *n == b.0).map(|i| 1 << i);
            // A stick that is no button has no bit.
            Some((bit.or_else(|| Stick::of(b.0).map(|_| 0))?, *b))
        }).collect();
        let mut overlay = Self {
            fonts: Fonts::load(Path::new(&folder))?, brand, payload, inputs, subtitles, heading: vec![], buttons,
            disc: game.disc, history: vec![], status_lines: HashMap::new(),
        };
        overlay.heading = overlay.make_heading(game)?;
        // Go back only as far as the history shows.
        let mut from = start;
        let mut distinct = 0;
        while from > 0 && distinct <= HISTORY {
            from -= 1;
            distinct += usize::from(from == 0 || inputs[from - 1] != inputs[from]);
        }
        inputs[from..start].iter().for_each(|&mask| overlay.remember(mask));
        Ok(overlay)
    }

    fn remember(&mut self, mut mask: u64) {
        if let Some(shift) = self.disc && self.buttons.iter().any(|(bit, button)| button.0 == CLOSE && mask & bit == 0) {
            mask &= !(0xFF << shift);
        }
        match self.history.last_mut() {
            Some((last, count)) if *last == mask => *count += 1,
            _ => {
                self.history.push((mask, 1));
                if self.history.len() > HISTORY {
                    self.history.remove(0);
                }
            }
        }
    }

    /// Split text into at most this many lines, or return None if it doesn't fit.
    fn wrap(&self, text: &str, face: Face, size: usize, lines: usize) -> Option<Vec<String>> {
        let mut out = vec![String::new()];
        for word in text.split_whitespace() {
            let last = out.last_mut()?;
            let longer = if last.is_empty() { word.to_string() } else { format!("{last} {word}") };
            if self.fonts.fits(face, size, &longer, PANEL) {
                *last = longer;
            } else if !last.is_empty() && self.fonts.fits(face, size, word, PANEL) {
                out.push(word.into());
            } else {
                return None;
            }
        }
        (out.len() <= lines).then_some(out)
    }

    /// The largest size that fits, trying these numbers of lines in turn.
    fn try_fit(&self, text: &str, face: Face, sizes: Range<usize>, lines: &[usize]) -> Option<(usize, Vec<String>)> {
        lines.iter().find_map(|&lines| {
            sizes.clone().rev().find_map(|size| Some((size, self.wrap(text, face, size, lines)?)))
        })
    }

    fn make_heading(&self, game: &Game) -> Result<Vec<Line>> {
        let about = [Some(platform(game.system).1), game.region, game.revision];
        let about: Vec<&str> = about.into_iter().flatten().filter(|t| !t.is_empty()).collect();
        let mut rows = vec![
            (game.title.to_string(), Face::SansBold, 22..31, &[1, 2][..], FG, None),
            (about.join(" · "), Face::Sans, 12..19, &[1], DIM, Some(28)),
        ];
        if let Some(by) = game.by.filter(|b| !b.is_empty()) {
            rows.push((format!("Exploit by {by}"), Face::Sans, 14..17, &[1, 2], DIM, Some(20)));
        }
        let (mut heading, mut y) = (vec![], 24);
        for (text, face, sizes, lines, color, height) in rows {
            let Some((size, lines)) = self.try_fit(&text, face, sizes, lines) else {
                bail!("too long for the video: {text:?}");
            };
            for line in lines {
                heading.push((y, line, (face, size), color));
                y += height.unwrap_or(size + 8);
            }
        }
        Ok(heading)
    }

    fn entering(&self, index: usize) -> bool {
        mark(self.subtitles, PAYLOAD_ENTRY).is_some_and(|(first, count)| (first..first + count + GRACE).contains(&index))
    }

    pub fn draw(&mut self, canvas: &mut Canvas, now: &Moment) {
        let mask = self.inputs[now.index];
        self.remember(mask);
        canvas.rectangle((GAME_WIDTH, 0), (WIDTH, HEIGHT), BG);
        for (y, text, font, color) in &self.heading {
            canvas.text(&self.fonts, (PAD, *y), text, *font, *color, Anchor::Left);
        }
        let done = now.executed_at.filter(|at| now.nanoseconds >= *at);
        let shown = done.unwrap_or(now.nanoseconds);
        let size = if shown < HOUR { 56 } else { 48 };
        let color = if done.is_some() { GOOD } else { FG };
        canvas.text(&self.fonts, (PAD, 164), &clock(shown), (Face::MonoBold, size), color, Anchor::Left);

        let (text, color) = self.status(now.index, done.is_some());
        let (size, lines) = self.fit_status(&text);
        for (row, line) in lines.iter().enumerate() {
            canvas.text(&self.fonts, (PAD, 232 + row * (size + 6)), line, (Face::SansBold, size), color, Anchor::Left);
        }
        self.draw_pad(canvas, mask);
        // The payload is only worth a look around the moment it takes over.
        let show = done.map_or_else(|| self.entering(now.index), |at| now.nanoseconds < at + LINGER);
        match (self.payload, now.before) {
            (Some(payload), Some(before)) if show => self.draw_memory(canvas, payload, now.memory, before, done.is_some()),
            _ => self.draw_recent(canvas),
        }
        canvas.rectangle((GAME_WIDTH, BRAND_TOP - 4), (WIDTH, BRAND_TOP), IDLE);
        let reach = GAME_WIDTH + (WIDTH - GAME_WIDTH) * (now.index + 1) / self.inputs.len();
        canvas.rectangle((GAME_WIDTH, BRAND_TOP - 4), (reach, BRAND_TOP), if done.is_some() { GOOD } else { PRESSED });
        if let Some(brand) = &self.brand {
            canvas.paste(brand, GAME_WIDTH * SCALE, BRAND_TOP * SCALE);
        }
    }

    fn status(&self, index: usize, done: bool) -> (String, Color) {
        if done {
            return match self.payload.and_then(|p| p.correct) {
                Some(false) => ("Payload ran, wrong result".into(), BAD),
                _ => ("Arbitrary code execution!".into(), GOOD),
            };
        }
        if self.payload.is_some() && index + SETTLE_FRAMES / 2 >= self.inputs.len() {
            return ("Payload did not run".into(), BAD);
        }
        if self.entering(index) {
            return ("Entering the payload".into(), PRESSED);
        }
        let setup = mark(self.subtitles, ACE_START).map_or(self.inputs.len(), |(first, _)| first);
        // The latest message wins. During the setup, one stays until the next. Falling back to
        // "Setting up the exploit" in every gap would flicker.
        let message = self.subtitles.iter().rev().find(|s| {
            let (first, count) = (s.first as usize, s.count as usize);
            s.message != ACE_START && s.message != PAYLOAD_ENTRY && first <= index && (index < first + count || first >= setup)
        });
        let otherwise = if index >= setup { "Setting up the exploit" } else { "Playing the game" };
        (message.map_or(otherwise, |s| &s.message).into(), FG)
    }

    fn fit_status(&mut self, text: &str) -> (usize, Vec<String>) {
        if let Some(fitted) = self.status_lines.get(text) {
            return fitted.clone();
        }
        let mut shown = text.to_string();
        let fitted = loop {
            // Two large lines read better than one small one.
            if let Some(fitted) = self.try_fit(&shown, Face::SansBold, 24..27, &[1])
                .or_else(|| self.try_fit(&shown, Face::SansBold, 16..24, &[2])) {
                break fitted;
            }
            let mut shorter = shown.trim_end_matches('…').to_string();
            shorter.pop();
            shown = shorter.trim_end().to_string() + "…";
        };
        self.status_lines.insert(text.into(), fitted.clone());
        fitted
    }

    fn draw_pad(&self, canvas: &mut Canvas, mask: u64) {
        const TOP: usize = 288;
        let second = self.buttons.iter().filter(|(_, button)| button.0.starts_with("p2 ")).count();
        if self.buttons.len() == PC_ENGINE_FIVE.len() {
            for player in 0..5 {
                let name = format!("Player {}", player + 1);
                canvas.text(&self.fonts, (PAD + player * PAD_STEP, TOP), &name, (Face::Sans, 14), DIM, Anchor::Left);
            }
        } else if second > 0 && second < self.buttons.len() {
            for (x, name) in [(0, "Player 1"), (224, "Player 2")] {
                canvas.text(&self.fonts, (PAD + x, TOP), name, (Face::Sans, 14), DIM, Anchor::Left);
            }
        }
        for &(bit, (name, shape, [x, y, w, h], label, _)) in &self.buttons {
            let (fill, ink) = if mask & bit != 0 { (PRESSED, BG) } else { (IDLE, DIM) };
            let radius = match shape {
                Rect => 5,
                Round => w / 2,
                Pill => h / 2,
            };
            canvas.rounded_rectangle((PAD + x, TOP + y), (PAD + x + w + 1, TOP + y + h + 1), radius, fill);
            if name == "touch" && mask & bit != 0 {
                let [_, _, across, down, ..] = mask.to_le_bytes().map(usize::from);
                let (x, y) = (PAD + x + across * (w - 6) / 255, TOP + y + down.min(191) * (h - 6) / 191);
                canvas.rounded_rectangle((x, y), (x + 7, y + 7), 3, BG);
            }
            if let Some(stick) = Stick::of(name) {
                let (across, down) = stick.place(mask);
                let (x, y) = (PAD + x + across * (w - 12) / 255, TOP + y + down * (h - 12) / 255);
                let color = if mask & bit != 0 { BG } else if bit == 0 && stick.moved(mask) { PRESSED } else { DIM };
                canvas.rounded_rectangle((x, y), (x + 13, y + 13), 6, color);
            }
            let font = (Face::MonoBold, if shape == Pill { 12 } else if w < 40 { 15 } else { 20 });
            let label = if name == CLOSE && mask & bit != 0 { format!("DISC {}", disc(mask, self.disc)) } else { label.into() };
            canvas.text(&self.fonts, (PAD + x + w / 2, TOP + y + h / 2), &label, font, ink, Anchor::Middle);
        }
    }

    fn draw_memory(&self, canvas: &mut Canvas, payload: &Payload, memory: &[u8], before: &[u8], done: bool) {
        let code = &payload.code[..];
        // It was intact when it ran, but the memory is often reused right after.
        let memory = if done { code } else { memory };
        let arrived = arrived(code, memory, before);
        let count = |part: &[bool]| part.iter().filter(|a| **a).count();
        // Only 64 bytes fit, so show the part being filled in, and end on the first one.
        let mut first = 0;
        if !done {
            let parts: Vec<&[bool]> = arrived.chunks(64).collect();
            let fullest = (0..parts.len()).filter(|&i| count(parts[i]) < parts[i].len())
                .max_by_key(|&i| (count(parts[i]), std::cmp::Reverse(i)));
            first = 64 * fullest.unwrap_or(parts.len() - 1);
            let text = format!("{} / {} bytes", count(&arrived), code.len());
            canvas.text(&self.fonts, (PAD + PANEL, LOWER), &text, (Face::Sans, 16), DIM, Anchor::Right);
        }
        let title = if done { "The payload that ran" } else { "Payload in memory" };
        canvas.text(&self.fonts, (PAD, LOWER), title, (Face::Sans, 16), DIM, Anchor::Left);
        for (i, (byte, arrived)) in memory.iter().zip(&arrived).skip(first).take(64).enumerate() {
            let place = (PAD + i % 16 * 26, LOWER + 26 + i / 16 * 22);
            let color = if *arrived { GOOD } else { IDLE };
            canvas.text(&self.fonts, place, &format!("{byte:02X}"), (Face::Mono, 16), color, Anchor::Left);
        }
    }

    fn draw_recent(&self, canvas: &mut Canvas) {
        let font = (Face::Sans, 16);
        canvas.text(&self.fonts, (PAD, LOWER), "Recent inputs", font, DIM, Anchor::Left);
        let step = if self.buttons.len() > 16 { 13 } else if self.buttons.len() > 12 { 19 } else { 26 };
        for (row, &(mask, count)) in self.history.iter().rev().enumerate() {
            let (y, color) = (LOWER + 26 + row * 22, if row == 0 { FG } else { DIM });
            if mask == 0 {
                canvas.text(&self.fonts, (PAD, y), "nothing", font, color, Anchor::Left);
            }
            // Longer names don't fit in columns.
            let sticks: Vec<&Stick> = self.buttons.iter().filter_map(|(_, button)| Stick::of(button.0)).collect();
            let listed = !sticks.is_empty() || self.disc.is_some() || self.buttons.len() == PC_ENGINE_FIVE.len();
            let mut names = vec![];
            for (i, (_, button)) in self.buttons.iter().enumerate().filter(|(_, (bit, _))| mask & bit != 0) {
                if listed {
                    names.push(if button.0 == CLOSE { format!("{}{}", button.4, disc(mask, self.disc)) } else { button.4.into() });
                } else {
                    canvas.text(&self.fonts, (PAD + i * step, y), button.4, (Face::Mono, 16), color, Anchor::Left);
                }
            }
            names.extend(sticks.iter().filter(|s| s.moved(mask)).map(|s| s.text(mask)));
            let mut x = 0;
            for (i, name) in names.iter().enumerate() {
                let width = name.chars().count() * 10 + 8;
                // Leave room for the number of frames, and for the dots unless this is the last one.
                let fits = x + width + if i + 1 < names.len() { 18 } else { 0 } <= PANEL - 100;
                canvas.text(&self.fonts, (PAD + x, y), if fits { name } else { "…" }, (Face::Mono, 16), color, Anchor::Left);
                if !fits {
                    break;
                }
                x += width;
            }
            let text = format!("{count} frame{}", if count == 1 { "" } else { "s" });
            canvas.text(&self.fonts, (PAD + PANEL, y), &text, font, color, Anchor::Right);
        }
    }
}

/// Which payload bytes have arrived, in whatever order they go in.
///
/// A byte that was right all along only counts once everything before it is right.
fn arrived(code: &[u8], memory: &[u8], before: &[u8]) -> Vec<bool> {
    let prefix = code.iter().zip(memory).take_while(|(want, now)| want == now).count();
    (0..code.len()).map(|i| memory[i] == code[i] && (i < prefix || memory[i] != before[i])).collect()
}

/// Without an emulator. These need the fonts.
#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: [u8; 128] = [0; 128];

    /// 128 bytes. Half are zero, like empty memory.
    fn code() -> Vec<u8> {
        [1, 0, 2, 0].repeat(32)
    }

    fn subtitles(list: &[(u32, u32, &str)]) -> Vec<Subtitle> {
        list.iter().map(|&(first, count, message)| Subtitle { first, count, message: message.into() }).collect()
    }

    fn overlay<'a>(payload: &'a Payload, subtitles: &'a [Subtitle]) -> Overlay<'a> {
        let buttons = ["a", "b", "select", "start", "right", "left", "up", "down", "r", "l", "power"];
        let game = Game { title: "Some Game", system: "gba", region: Some("USA"), revision: None, buttons: &buttons, disc: None, by: Some("Someone") };
        Overlay::new(&game, Some(payload), &[0; 5000], subtitles, 0).unwrap()
    }

    /// What the panel says on a frame.
    fn texts(panel: &mut Overlay, index: usize, memory: &[u8], executed_at: Option<u64>) -> Vec<String> {
        let mut canvas = Canvas::new(WIDTH, HEIGHT, BG);
        panel.draw(&mut canvas, &Moment { index, nanoseconds: 0, executed_at, memory, before: Some(&EMPTY) });
        canvas.said
    }

    #[test]
    fn says_what_happens() {
        let payload = Payload { code: code(), addr: 0, correct: None };
        let subtitles = subtitles(&[(50, 20, "Early detour"), (100, 10, ACE_START), (150, 20, "Buying potions"),
            (300, 20, "Selling potions"), (1000, 200, PAYLOAD_ENTRY)]);
        let mut panel = overlay(&payload, &subtitles);
        let has = |said: &[String], text: &str| said.iter().any(|s| s == text);
        for (index, status) in [
            (0, "Playing the game"), (50, "Early detour"), (70, "Playing the game"), (100, "Setting up the exploit"),
            (149, "Setting up the exploit"), (150, "Buying potions"), (299, "Buying potions"), (300, "Selling potions"),
            (999, "Selling potions"), (1000, "Entering the payload"), (1319, "Entering the payload"),
            (1320, "Selling potions"), (4940, "Payload did not run"),
        ] {
            let said = texts(&mut panel, index, &EMPTY, None);
            assert!(has(&said, status), "{index} {status} {said:?}");
            // The payload view only shows while the payload goes in.
            assert_eq!(has(&said, "Payload in memory"), (1000..1320).contains(&index), "{index}");
        }

        let backwards = [&EMPTY[..64], &payload.code[64..]].concat();
        let said = texts(&mut panel, 1100, &backwards, None);
        assert!(has(&said, "32 / 128 bytes"));
        assert!(has(&said, "01"), "should show the half that is being filled");
        // Once it has run, the view keeps showing the payload, even if its memory is reused.
        let said = texts(&mut panel, 1100, &EMPTY, Some(0));
        assert!(has(&said, "The payload that ran") && has(&said, "Arbitrary code execution!"));
        assert_eq!(said.iter().filter(|s| *s == "01").count(), 16);
    }

    #[test]
    fn counts_bytes_in_any_order() {
        let code = code();
        let count = |memory: &[u8]| arrived(&code, memory, &EMPTY).iter().filter(|a| **a).count();
        assert_eq!(count(&EMPTY), 0);
        assert_eq!(count(&[&code[..10], &EMPTY[10..]].concat()), 10);
        assert_eq!(count(&[&EMPTY[..64], &code[64..]].concat()), 32);
        assert_eq!(count(&code), 128);
    }

    #[test]
    fn fits_any_message() {
        let payload = Payload { code: code(), addr: 0, correct: None };
        let mut panel = overlay(&payload, &[]);
        // Messages that don't fit on one line wrap instead of shrinking.
        for message in ["Jacking out with the cubes still alive", "Prism + VarSwrd: one swing hits him six times",
            "The debris frees the wrong slots: cubes survive"] {
            let (size, lines) = panel.fit_status(message);
            assert!(size >= 22 && lines.len() == 2, "{size} {lines:?}");
        }
        assert_eq!(panel.fit_status("Playing the game"), (26, vec!["Playing the game".to_string()]));
        for message in ["word ".repeat(40), "x".repeat(200)] {
            let (size, lines) = panel.fit_status(message.trim());
            assert!(lines.len() <= 2 && size >= 16, "{lines:?}");
        }
    }

    #[test]
    fn shows_the_inputs_before_a_late_start() {
        let payload = Payload { code: code(), addr: 0, correct: None };
        let inputs = [vec![1; 9], vec![2; 3], vec![0; 2], vec![4; 1], vec![8; 5], vec![0; 200]].concat();
        let game = Game { title: "x", system: "gba", region: None, revision: None, buttons: &["a", "b", "select", "start"], disc: None, by: None };
        let panel = |start| Overlay::new(&game, Some(&payload), &inputs, &[], start).unwrap().history;
        assert_eq!(panel(20), [(2, 3), (0, 2), (4, 1), (8, 5)]);
        assert_eq!(panel(10), [(1, 9), (2, 1)]);
        assert_eq!(panel(0), []);

        // A disc number without the button that puts it in changes nothing.
        let inputs = [0, 1 << 24, 2 << 24, 2 | 1 << 24, 2 | 2 << 24, 0];
        let game = Game { title: "x", system: "psx", region: None, revision: None, buttons: &["open tray", CLOSE], disc: Some(24), by: None };
        let panel = Overlay::new(&game, Some(&payload), &inputs, &[], 5).unwrap();
        assert_eq!(panel.history, [(0, 3), (2 | 1 << 24, 1), (2 | 2 << 24, 1)]);
    }
}
