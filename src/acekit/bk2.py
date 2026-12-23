"""Read and write BizHawk movies (.bk2) for BizHawk's SameBoy core.

Reading is stricter than BizHawk: anything ambiguous, or that could change the
starting state of the machine, is rejected.
"""

import hashlib
import io
import json
import re
import zipfile

# Bit n of an input mask. POWER power-cycles the console on that frame.
BUTTONS = ("right", "left", "up", "down", "a", "b", "select", "start")
POWER = 0x100

CORE = "SameBoy"
CONSOLES = {"DMG_B": 0x002, "CGB_E": 0x205}

_COLUMNS = (("Up", "U", 0x04), ("Down", "D", 0x08), ("Left", "L", 0x02), ("Right", "R", 0x01),
            ("Start", "S", 0x80), ("Select", "s", 0x40), ("B", "B", 0x20), ("A", "A", 0x10),
            ("Power", "P", POWER))
_LOG_KEY = "LogKey:#" + "".join(name + "|" for name, _, _ in _COLUMNS)
_LINE = re.compile(r"\|" + "".join(f"[.{c}]" for _, c, _ in _COLUMNS) + r"\|")
_SYNC_TYPE = ("BizHawk.Emulation.Cores.Nintendo.Sameboy.Sameboy+SameboySyncSettings, "
              "BizHawk.Emulation.Cores")
_MAX_FILES = 32
_MAX_LUMP = 64 << 20


class InvalidMovie(ValueError):
    pass


def _sync_settings(console):
    return {"$type": _SYNC_TYPE, "EnableBIOS": False, "ConsoleMode": CONSOLES[console],
            "UseRealTime": False, "RTCDivisorOffset": 0, "NoJoypadBounce": True}


def write_movie(path, inputs, rom, console="DMG_B"):
    """Write one input mask per frame as a movie that starts from power-on."""
    header = {
        "MovieVersion": "BizHawk v2.0.0",
        "Platform": "GB" if console == "DMG_B" else "GBC",
        "Core": CORE,
        "GameName": "ACE task",
        "SHA1": hashlib.sha1(rom).hexdigest().upper(),
        "rerecordCount": "0",
    }
    log = ["[Input]", _LOG_KEY]
    for mask in inputs:
        log.append("|" + "".join(c if mask & bit else "." for _, c, bit in _COLUMNS) + "|")
    log.append("[/Input]")
    lumps = {
        "BizState 1.0": "2",
        "Header.txt": "\n".join(f"{k} {v}" for k, v in header.items()),
        "Comments.txt": "",
        "Subtitles.txt": "",
        "SyncSettings.json": json.dumps({"o": _sync_settings(console)}),
        "Input Log.txt": "\n".join(log),
    }
    with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as z:
        for name, text in lumps.items():
            # A fixed date keeps output reproducible.
            z.writestr(zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0)), text + "\n",
                       zipfile.ZIP_DEFLATED)


def _lump(archive, names, name):
    if name not in names:
        raise InvalidMovie(f"missing {name!r}")
    with archive.open(names[name]) as f:
        data = f.read(_MAX_LUMP + 1)
    if len(data) > _MAX_LUMP:
        raise InvalidMovie(f"{name!r} is too large")
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        raise InvalidMovie(f"{name!r} is not UTF-8") from None


def read_movie(data, rom, console, max_frames):
    """Check a movie against a task's machine and return its input masks."""
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            entries = archive.infolist()
            names = {e.filename: e for e in entries}
            if len(entries) > _MAX_FILES or len(names) != len(entries):
                raise InvalidMovie("too many or duplicate files in the archive")
            header_text = _lump(archive, names, "Header.txt")
            sync_text = _lump(archive, names, "SyncSettings.json")
            log = _lump(archive, names, "Input Log.txt")
    except InvalidMovie:
        raise
    except Exception as e:  # zipfile raises many types on malformed input.
        raise InvalidMovie(f"not a readable .bk2: {type(e).__name__}") from None

    header = {}
    for line in header_text.splitlines():
        key, _, value = line.partition(" ")
        if key in header:
            raise InvalidMovie(f"duplicate header {key!r}")
        header[key] = value.strip()
    for key in ("StartsFromSavestate", "StartsFromSaveRam"):
        if header.get(key, "False").lower() != "false":
            raise InvalidMovie("movie must start from power-on, without save data")
    if header.get("Core") != CORE:
        raise InvalidMovie(f"movie must use the {CORE} core")
    if header.get("SHA1", "").upper() != hashlib.sha1(rom).hexdigest().upper():
        raise InvalidMovie("movie was made for a different ROM")

    expected = _sync_settings(console)
    try:
        sync = json.loads(sync_text)["o"]
        matches = {**expected, **sync} == expected
    except (ValueError, KeyError, TypeError, RecursionError):
        raise InvalidMovie("unreadable sync settings") from None
    if not matches or "ConsoleMode" not in sync:
        raise InvalidMovie("sync settings do not match the task's machine")

    inputs, seen_key = [], False
    for line in log.splitlines():
        if line == _LOG_KEY and not seen_key and not inputs:
            seen_key = True
        elif _LINE.fullmatch(line) and seen_key:
            inputs.append(sum(bit for c, (_, _, bit) in zip(line[1:], _COLUMNS) if c != "."))
            if len(inputs) > max_frames:
                raise InvalidMovie(f"movie is longer than {max_frames} frames")
        elif line not in ("", "[Input]", "[/Input]"):
            raise InvalidMovie(f"unexpected input log line: {line[:80]!r}")
    return inputs
