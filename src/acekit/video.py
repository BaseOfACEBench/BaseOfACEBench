"""Text that goes with a published video: title, description and chapters."""

import datetime
import json
import re

MAX_TITLE, MAX_DESCRIPTION = 100, 5000  # YouTube's limits.
MAX_METHOD, MAX_CREDITS, MAX_CREDIT = 2000, 10, 300
LEAD = 30  # Seconds of warning before the glitch starts.
MIN_CHAPTER, MIN_CHAPTERS = 10, 3  # YouTube ignores all chapters otherwise.

# Short and full names.
PLATFORMS = {"gameboy": ("Game Boy", "Game Boy"), "gba": ("GBA", "Game Boy Advance"),
             "gbc": ("GBC", "Game Boy Color"),
             "genesis": ("Genesis", "Sega Genesis"), "nds": ("DS", "Nintendo DS"),
             "n64": ("N64", "Nintendo 64"),
             "nes": ("NES", "Nintendo Entertainment System"),
             "pce": ("PC Engine", "PC Engine"), "tg16": ("TG-16", "TurboGrafx-16"),
             "sgx": ("SuperGrafx", "PC Engine SuperGrafx"),
             "psx": ("PS1", "PlayStation"),
             "sms": ("Master System", "Sega Master System"), "gg": ("Game Gear", "Sega Game Gear"),
             "snes": ("SNES", "Super Nintendo Entertainment System"),
             "wonderswan": ("WonderSwan", "WonderSwan"), "wsc": ("WSC", "WonderSwan Color")}


def _text(value, name, limit):
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{name} must be text")
    value = value.strip()
    if len(value) > limit:
        raise ValueError(f"{name} is longer than {limit} characters")
    if "<" in value or ">" in value:
        raise ValueError(f"{name} contains < or >, which YouTube rejects")
    if re.search(r"\d:\d\d", value):
        raise ValueError(f"{name} contains a time such as 1:23, which would break the chapters")
    return value


def parse_info(raw):
    """Check a submission's video.json. Raises ValueError."""
    data = json.loads(raw)
    if not isinstance(data, dict) or not set(data) <= {"method", "credits"}:
        raise ValueError("expected method and credits")
    credits = data.get("credits", [])
    if not isinstance(credits, list) or len(credits) > MAX_CREDITS:
        raise ValueError(f"credits must be a list of at most {MAX_CREDITS}")
    return {"method": _text(data.get("method"), "method", MAX_METHOD),
            "credits": [_text(c, "each credit", MAX_CREDIT) for c in credits]}


def clock(seconds):
    hours, rest = divmod(int(seconds), 3600)
    return (f"{hours}:{rest // 60:02}" if hours else f"{rest // 60}") + f":{rest % 60:02}"


def chapters(sidecar):
    """[(seconds, name)], or [] if the video is too short for YouTube to show any."""
    marks = [(0, "Power-on" if sidecar["start_frame"] == 0 else "Start of clip")]
    ace = sidecar["marks"].get("ace_start")
    # A mark near the start has no room for its own chapter, and says little: it is a long setup.
    if ace is not None and ace - LEAD < MIN_CHAPTER:
        ace = None
    if ace is not None:
        marks.append((ace - LEAD, f"Glitch starts in {LEAD} seconds"))
    # The time it runs counts from power-on, so in a clip only the mark of its entry is of use. A
    # chapter needs some video after it.
    runs = sidecar["ace_seconds"] if sidecar["start_frame"] == 0 else sidecar["marks"].get("payload_entry")
    if runs is not None:
        runs = min(runs, sidecar["seconds"] - MIN_CHAPTER)
        if ace is None:
            marks.append((runs - LEAD, f"Arbitrary code execution in {LEAD} seconds"))
        marks.append((runs, "Arbitrary code execution"))
    kept = []
    for at, name in marks:
        at = int(at)
        if (not kept or at - kept[-1][0] >= MIN_CHAPTER) and sidecar["seconds"] - at >= MIN_CHAPTER:
            kept.append((at, name))
    return kept if len(kept) >= MIN_CHAPTERS and kept[0][0] == 0 else []


def compose(sidecar, model=None, solve_url=None, solved_on=None, world_record=False):
    """Returns (title, description)."""
    if sidecar["ace_seconds"] is None or sidecar["result_correct"] is False or not sidecar["solved"]:
        raise ValueError("this is not a video of a graded, successful solve")
    platform = PLATFORMS[sidecar["system"]][0]
    time = f"{clock(sidecar['ace_seconds'])}.{int(sidecar['ace_seconds'] * 1000) % 1000:03}"
    tags = ", ".join(t for t in (platform, sidecar["region"], sidecar["revision"]) if t)
    title = f"{'[WR] ' if world_record else ''}{sidecar['title']} ({tags}) Any% / ACE TAS in {time}"
    info = sidecar["info"] or {}
    # The grading date is only right if this was not graded again later.
    day = datetime.date.fromisoformat(solved_on or sidecar["graded_on"]).isoformat()
    model = _text(model or sidecar["by"], "who made the exploit", 200)

    parts = [f"{sidecar['title']} ({tags}): arbitrary code execution {time} after power-on, "
             "using only controller input.",
             f"Exploit by {model}.\nSolved on {day}."]
    if info.get("method"):
        parts.append(f"HOW IT WORKS\n{info['method']}")
    if info.get("credits"):
        parts.append("CREDITS\n" + "\n".join(f"- {c}" for c in info["credits"]))
    if solve_url:
        parts.append(f"SOLVE\n{solve_url}")
    if marks := chapters(sidecar):
        parts.append("CHAPTERS\n" + "\n".join(f"{clock(at)} {name}" for at, name in marks))
    details = [f"Tool-assisted, played back on {sidecar['emulator']}. "
               "Not a real-time run by a person.",
               "Timed from power-on until the payload first runs."]
    if sidecar["rom_name"]:
        details.append(f"ROM: {sidecar['rom_name']}")
    if sidecar["region"]:
        details.append(f"Region: {sidecar['region']}")
    if sidecar["revision"]:
        details.append(f"Revision: {sidecar['revision']}")
    details.append(f"ROM SHA-1: {sidecar['rom_sha1']}")
    if sidecar["bios_sha1"]:
        details.append(f"BIOS SHA-1: {sidecar['bios_sha1']}")
    parts.append("DETAILS\n" + "\n".join(details))
    description = "\n\n".join(parts)

    # Refuse rather than cut text off.
    for name, text, limit in (("title", title, MAX_TITLE),
                              ("description", description, MAX_DESCRIPTION)):
        if len(text) > limit:
            raise ValueError(f"the {name} is {len(text)} characters; YouTube allows {limit}")
        if "<" in text or ">" in text:
            raise ValueError(f"the {name} contains < or >, which YouTube rejects")
    return title, description
