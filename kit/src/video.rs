//! Text that goes with a published video.

/// Short and full names of a system.
pub fn platform(system: &str) -> (&'static str, &'static str) {
    match system {
        "gba" => ("GBA", "Game Boy Advance"),
        "gbc" => ("GBC", "Game Boy Color"),
        "genesis" => ("Genesis", "Sega Genesis"),
        "pce" => ("PC Engine", "PC Engine"),
        "pcecd" => ("PC Engine CD", "PC Engine CD"),
        "ngpc" => ("NGPC", "Neo Geo Pocket Color"),
        "tg16" => ("TG-16", "TurboGrafx-16"),
        "sgx" => ("SuperGrafx", "PC Engine SuperGrafx"),
        "psx" => ("PS1", "PlayStation"),
        "snes" => ("SNES", "Super Nintendo Entertainment System"),
        "n64" => ("N64", "Nintendo 64"),
        "nds" => ("DS", "Nintendo DS"),
        "saturn" => ("Saturn", "Sega Saturn"),
        "segacd" => ("Sega CD", "Sega CD"),
        "sms" => ("Master System", "Sega Master System"),
        "gg" => ("Game Gear", "Sega Game Gear"),
        "nes" => ("NES", "Nintendo Entertainment System"),
        "wonderswan" => ("WonderSwan", "WonderSwan"),
        "wsc" => ("WSC", "WonderSwan Color"),
        _ => ("Game Boy", "Game Boy"),
    }
}
