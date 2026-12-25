//! Text that goes with a published video.

/// Short and full names of a system.
pub fn platform(system: &str) -> (&'static str, &'static str) {
    match system {
        "gba" => ("GBA", "Game Boy Advance"),
        "genesis" => ("Genesis", "Sega Genesis"),
        "nes" => ("NES", "Nintendo Entertainment System"),
        _ => ("Game Boy", "Game Boy"),
    }
}
