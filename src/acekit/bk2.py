"""Read and write BizHawk movies (.bk2).

Reading is stricter than BizHawk: anything ambiguous, or that could change the
starting state of the machine, is rejected.
"""

import hashlib
import io
import json
import re
import zipfile
from dataclasses import dataclass

_MAX_FILES = 32
_MAX_LUMP = 64 << 20
_MAX_SUBTITLES = 100

# Subtitles with these messages tell the renderer what is happening.
ACE_START, PAYLOAD_ENTRY = "ACE start", "Payload entry"

# BizHawk's own names for the buttons.
_NAMES = {"up": "Up", "down": "Down", "left": "Left", "right": "Right", "start": "Start",
          "select": "Select", "b": "B", "a": "A", "c": "C", "l": "L", "r": "R",
          "reset": "Reset", "power": "Power"}


@dataclass(frozen=True)
class Console:
    """How BizHawk describes one machine in a movie."""

    platform: str
    core: str
    # Bit n of an input mask is buttons[n]. The last one is Power, which
    # power-cycles the console on that frame.
    buttons: tuple
    # Groups of (button, letter), in the order BizHawk writes them.
    groups: tuple
    sync_type: str
    sync: dict
    axes: tuple = ()  # Analog inputs. They must stay at zero.
    # Settings BizHawk overrides while a movie plays, so their values don't matter.
    ignored: tuple = ()
    # Settings that a movie must state, as BizHawk's default is another machine.
    required: tuple = ()
    player: str = ""  # What BizHawk puts before the names in the last group.
    needs_bios: bool = False

    def __post_init__(self):
        columns = [column for group in self.groups for column in group]
        bits = [1 << self.buttons.index(name) for name, _ in columns]
        neutral = "".join(f"{0:5}," for _ in self.axes)
        names = [[_NAMES[name] for name, _ in group] for group in self.groups]
        names[-1] = [*self.axes, *(self.player + name for name in names[-1])]
        set_ = object.__setattr__
        set_(self, "_bits", bits)
        set_(self, "_prefix", "|" + neutral)
        set_(self, "_log_key", "LogKey:" + "".join(
            "#" + "".join(n + "|" for n in group) for group in names))
        set_(self, "_line", re.compile(re.escape("|" + neutral) + r"\|".join(
            "".join(f"[.{c}]" for _, c in group) for group in self.groups) + r"\|"))

    def _write_line(self, mask):
        return self._prefix + "|".join(
            "".join(letter if mask & 1 << self.buttons.index(name) else "." for name, letter in group)
            for group in self.groups) + "|"

    def _read_line(self, line):
        marks = line[len(self._prefix):].replace("|", "")
        return sum(bit for ch, bit in zip(marks, self._bits) if ch != ".")

    def mask(self, *names):
        """The input mask for some buttons, such as mask("a", "start")."""
        return sum(1 << self.buttons.index(n) for n in set(names))


def _gameboy(platform, mode):
    return Console(
        platform=platform, core="SameBoy",
        buttons=("right", "left", "up", "down", "a", "b", "select", "start", "power"),
        groups=((("up", "U"), ("down", "D"), ("left", "L"), ("right", "R"), ("start", "S"),
                 ("select", "s"), ("b", "B"), ("a", "A"), ("power", "P")),),
        sync_type="BizHawk.Emulation.Cores.Nintendo.Sameboy.Sameboy+SameboySyncSettings, "
                  "BizHawk.Emulation.Cores",
        sync={"EnableBIOS": False, "ConsoleMode": mode, "UseRealTime": False,
              "RTCDivisorOffset": 0, "NoJoypadBounce": True},
        required=("ConsoleMode",))


CONSOLES = {
    "DMG_B": _gameboy("GB", 0x002),
    "CGB_E": _gameboy("GBC", 0x205),
    "AGB": Console(
        platform="GBA", core="mGBA",
        buttons=("a", "b", "select", "start", "right", "left", "up", "down", "r", "l", "power"),
        groups=((("up", "U"), ("down", "D"), ("left", "L"), ("right", "R"), ("start", "S"),
                 ("select", "s"), ("b", "B"), ("a", "A"), ("l", "l"), ("r", "r"), ("power", "P")),),
        axes=("Tilt X", "Tilt Y", "Tilt Z", "Light Sensor"),
        sync_type="BizHawk.Emulation.Cores.Nintendo.GBA.MGBAHawk+SyncSettings, "
                  "BizHawk.Emulation.Cores",
        sync={"SkipBios": False, "RTCUseRealTime": False, "RTCInitialTime": "2010-01-01T00:00:00",
              "SubframeInput": False, "OverrideSaveType": -1, "OverrideRtc": 0,
              "OverrideRumble": 0, "OverrideLightSensor": 0, "OverrideGyro": 0,
              "OverrideTilt": 0, "OverrideGbPlayerDetect": False,
              "OverrideVbaBugCompat": False, "OverridePokemonRomhackDetect": True},
        ignored=("SkipBios", "RTCUseRealTime"),
        needs_bios=True),
    # A North American console without a boot ROM, and one 3-button pad.
    "MD1_US": Console(
        platform="GEN", core="Genplus-gx",
        buttons=("up", "down", "left", "right", "b", "c", "a", "start", "reset", "power"),
        groups=((("power", "P"), ("reset", "r")),
                (("up", "U"), ("down", "D"), ("left", "L"), ("right", "R"),
                 ("a", "A"), ("b", "B"), ("c", "C"), ("start", "S"))),
        player="P1 ",
        sync_type="BizHawk.Emulation.Cores.Consoles.Sega.gpgx.GPGX+GPGXSyncSettings, "
                  "BizHawk.Emulation.Cores",
        # native/genshim.c starts the core with the same values.
        sync={"UseSixButton": False, "ControlTypeLeft": 1, "ControlTypeRight": 0, "Region": 1,
              "ForceVDP": 0, "LoadBIOS": False, "Overscan": 0, "GGExtra": False,
              "SMSFMSoundChip": 1, "GenesisFMSoundChip": 0, "Filter": 1, "LowPassRange": 0x6666,
              "LowFreq": 880, "HighFreq": 5000, "LowGain": 1.0, "MidGain": 1.0, "HighGain": 1.0,
              "BackdropColor": 0xFFFF00FF, "SpritesAlwaysOnTop": False},
        required=("ControlTypeRight", "Region")),
}


def _sha1(data):
    return hashlib.sha1(data).hexdigest().upper()


class InvalidMovie(ValueError):
    pass


def write_movie(path, inputs, rom, console="DMG_B", bios=None, subtitles=()):
    """Write one input mask per frame as a movie that starts from power-on.

    `rom` and `bios` are the file contents. Only their hashes go into the movie.
    `subtitles` are (first frame, number of frames, message). BizHawk shows them.
    """
    c = CONSOLES[console]
    if c.needs_bios and bios is None:
        raise ValueError(f"{console} movies need the BIOS")
    header = {
        "MovieVersion": "BizHawk v2.0.0",
        "Platform": c.platform,
        "Core": c.core,
        "GameName": "ACE task",
        "SHA1": _sha1(rom),
        "rerecordCount": "0",
    }
    if c.needs_bios:
        header["FirmwareSHA1"] = _sha1(bios)
    lines = {}
    log = ["[Input]", c._log_key]
    for mask in inputs:
        if mask not in lines:
            lines[mask] = c._write_line(mask)
        log.append(lines[mask])
    log.append("[/Input]")
    lumps = {
        "BizState 1.0": "2",
        "Header.txt": "\n".join(f"{k} {v}" for k, v in header.items()),
        "Comments.txt": "",
        "Subtitles.txt": "\n".join(
            f"subtitle {int(first)} 0 0 {int(count)} FFFFFFFF {' '.join(message.split())}"
            for first, count, message in sorted(subtitles)),
        "SyncSettings.json": json.dumps({"o": {"$type": c.sync_type, **c.sync}}),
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


def read_subtitles(data):
    """The movie's subtitles as (first frame, number of frames, message), in order.

    They never affect the game or the verdict, so unusable ones are skipped.
    """
    found = []
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as archive, archive.open("Subtitles.txt") as f:
            text = f.read(1 << 16).decode("utf-8-sig", "replace")
    except Exception:  # zipfile raises many types on malformed input.
        return []
    for line in text.splitlines():
        m = re.fullmatch(r"subtitle (\d{1,9}) -?\d{1,9} -?\d{1,9} (\d{1,9}) [0-9A-Fa-f]{1,8} (.{1,200})",
                         line.strip(), re.ASCII)
        if m and len(found) < _MAX_SUBTITLES:
            found.append((int(m[1]), int(m[2]), m[3].strip()))
    return sorted(found)


def read_movie(data, rom, console, max_frames, bios=None):
    """Check a movie against a task's machine and return its input masks."""
    c = CONSOLES[console]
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
    if header.get("Core") != c.core:
        raise InvalidMovie(f"movie must use the {c.core} core")
    if header.get("SHA1", "").upper() != _sha1(rom):
        raise InvalidMovie("movie was made for a different ROM")

    if c.needs_bios and header.get("FirmwareSHA1", "").upper() != _sha1(bios):
        raise InvalidMovie("movie was made with a different BIOS, or does not name it")

    expected = {"$type": c.sync_type, **c.sync}
    try:
        sync = json.loads(sync_text)["o"]
        given = {**expected, **sync}
        for key in c.ignored:
            given[key] = expected[key]
    except (ValueError, KeyError, TypeError, RecursionError):
        raise InvalidMovie("unreadable sync settings") from None
    if given != expected or "$type" not in sync:
        raise InvalidMovie("sync settings do not match the task's machine")
    if missing := [key for key in c.required if key not in sync]:
        raise InvalidMovie(f"sync settings must state {', '.join(missing)}")

    masks = {}
    inputs, seen_key = [], False
    for line in log.splitlines():
        if line in masks and seen_key:
            inputs.append(masks[line])
        elif line == c._log_key and not seen_key:
            seen_key = True
        elif c._line.fullmatch(line) and seen_key:
            masks[line] = c._read_line(line)
            inputs.append(masks[line])
        elif line not in ("", "[Input]", "[/Input]"):
            raise InvalidMovie(f"unexpected input log line: {line[:80]!r}")
        if len(inputs) > max_frames:
            raise InvalidMovie(f"movie is longer than {max_frames} frames")
    return inputs
