import io
import json
import re
import zipfile

from acekit import pce, saturn
from acekit.bk2 import CONSOLES, InvalidMovie, read_movie, read_subtitles, write_movie
from acekit.n64 import pads
from acekit.nds import touch
from acekit.psx import OPEN_TRAY, insert, sticks

CARTRIDGE = b"rom"


def disc(fill):
    """An image of a disc with 30 sectors."""
    return b"".join(b"\0" + b"\xff" * 10 + bytes([0, 0, 2, n, 2]) + bytes([fill]) * 2336 for n in range(30))


def data_disc(text, sector=0):
    """An image of a disc with 30 sectors of mode 1, with this at the start of one of them."""
    return b"".join(b"\0" + b"\xff" * 10 + bytes([0, 0, 2, n, 1]) + (text if n == sector else b"").ljust(2336, b"\1") for n in range(30))


# By platform, or for the Sega CD, whose platform is the Genesis, by the start of the console's name.
DISCS = {"PSX": disc(1), "PCECD": data_disc(b"PC Engine CD-ROM SYSTEM", 1), "SCD": data_disc(b"SEGADISCSYSTEM"),
         "SAT": data_disc(b"SEGA SEGASATURN ")}
BIOS = {"PSX": 0x80000, "PCECD": 0x40000, "SCD": 0x20000, "SAT": 0x80000}


def edit(good, name, change):
    """Rebuild a movie with one file changed."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(good)) as src, zipfile.ZipFile(out, "w") as dst:
        for n in src.namelist():
            text = src.read(n).decode()
            changed = change(text) if n == name else text
            assert n != name or changed != text, "this edit does nothing"
            dst.writestr(n, changed)
    return out.getvalue()


def rejected(*args):
    try:
        read_movie(*args)
    except InvalidMovie:
        return True
    return False


for console, c in CONSOLES.items():
    kind = "SCD" if console.startswith("SCD_") else c.platform
    ROM = DISCS.get(kind, CARTRIDGE)
    bios = bytes(BIOS.get(kind, 4)) if c.needs_bios else None
    masks = [0] + [1 << i for i in range(len(c.buttons))] + [(1 << len(c.buttons)) - 1]
    buf = io.BytesIO()
    write_movie(buf, masks, ROM, console, bios)
    good = buf.getvalue()
    assert read_movie(good, ROM, console, 100, bios) == masks

    subs = [(3, 40, "ACE start"), (9, 5, "Payload entry")]
    buf = io.BytesIO()
    write_movie(buf, masks, ROM, console, bios, subtitles=subs[::-1])
    assert read_subtitles(buf.getvalue()) == subs and read_subtitles(good) == []
    assert read_movie(buf.getvalue(), ROM, console, 100, bios) == masks
    # Unusable subtitles are skipped, and never make a movie invalid.
    odd = edit(good, "Subtitles.txt", lambda t: "subtitle x\nsubtitle -1 0 0 5 FF a\nsubtitle 7 0 0 5 FF ok\n")
    assert read_subtitles(odd) == [(7, 5, "ok")] and read_movie(odd, ROM, console, 100, bios) == masks
    assert read_subtitles(b"junk") == []

    def header(old, new):
        return edit(good, "Header.txt", lambda t: t.replace(old, new) if old else t + new)

    def sync(**kw):
        def change(text):
            d = json.loads(text)
            d["o"].update(kw)
            return json.dumps(d)
        return edit(good, "SyncSettings.json", change)

    def log(old, new):
        return edit(good, "Input Log.txt", lambda t: t.replace(old, new, 1))

    swan = c.platform == "WSWAN"
    up, down = ("P1 X1", "P1 X2") if swan else ("P1 DPad U", "P1 DPad D") if c.platform == "N64" else (c.player + ("D-Pad " if c.platform == "PSX" else "") + name for name in ("Up", "Down"))
    bad = {
        "savestate": header("", "StartsFromSavestate True\n"),
        "save RAM": header("", "StartsFromSaveRam true\n"),
        "duplicate header": header("", f"Core {c.core}\n"),
        "other core": header(f"Core {c.core}", "Core Gambatte"),
        "unknown setting": sync(Surprise=1),
        "reordered buttons": log(f"{up}|{down}|", f"{down}|{up}|"),
        "wrong column": log("|1.", "|2.") if swan else log("U.", "D."),
        "no log key": log("LogKey:", "Other:"),
        "not a zip": b"PK\x03\x04garbage",
        "empty": b"",
    }
    if c.platform == "PSX":
        bad |= {
            "no BIOS named": header("PSX_Firmware_", "Something_"),
            "core setting": sync(MednafenValues={"psx.region_default": "jp"}),
            "other pad": sync(PortDevices={"0": "gamepad"}),
            "stick too far": log("  128,", "  256,"),
            "disc that isn't there": log("|    0,", "|    1,"),
            "disc 255": log("|    0,", "|  255,"),
            "negative stick": log("  128,", "   -1,"),
        }
        assert rejected(good, ROM, console, 100, bytes([1]) + bios[1:])
        assert rejected(good, disc(2), console, 100, bios)
        # Taking the disc out, and putting it or nothing in.
        trays = [OPEN_TRAY, insert(0), OPEN_TRAY, insert(None)]
        buf = io.BytesIO()
        write_movie(buf, trays, ROM, console, bios)
        assert read_movie(buf.getvalue(), ROM, console, 100, bios) == trays
        with zipfile.ZipFile(buf) as movie:
            assert "|   -1,...c|" in movie.read("Input Log.txt").decode()
        # Every place of every stick is its own input, and the middle is 0.
        places = [sticks(left_x=n, right_y=255 - n) | n for n in range(256)] + [sticks(left_y=n, right_x=n) for n in range(256)]
        assert sticks() == 0 and len(set(places)) == 512
        buf = io.BytesIO()
        write_movie(buf, places, ROM, console, bios)
        assert read_movie(buf.getvalue(), ROM, console, 1000, bios) == places
        with zipfile.ZipFile(buf) as movie:
            assert "|    0,....|  255,  128,  128,  255," in movie.read("Input Log.txt").decode()
    elif c.platform == "PCECD":
        bad |= {
            "no BIOS named": header("PCECD_Firmware_Bios", "Something"),
            "core setting": sync(MednafenValues={"pce.arcadecard": "0"}),
            "Reset": log("|    0,..", "|    0,.r"),
            "disc that isn't there": log("|    0,", "|    1,"),
        }
        assert rejected(good, ROM, console, 100, bytes([1]) + bios[1:]) and rejected(good, data_disc(b"PC Engine", 1), console, 100, bios)
        assert rejected(good, disc(1), console, 100, bios)
        trays = [pce.OPEN_TRAY, pce.insert(0) | 1, pce.OPEN_TRAY, pce.insert(None)]
        buf = io.BytesIO()
        write_movie(buf, trays, ROM, console, bios)
        assert read_movie(buf.getvalue(), ROM, console, 100, bios) == trays
        with zipfile.ZipFile(buf) as movie:
            lines = movie.read("Input Log.txt").decode().split("\n")
        idle = "|" + "." * 14
        assert f"|    0,..!.{idle * 5}|" in lines and f"|   -1,...!{idle * 5}|" in lines, lines
        assert f"|    0,...!|{'.' * 13}1{idle * 4}|" in lines, lines
    elif c.platform == "SAT":
        bad |= {
            "no BIOS named": header("SAT_Firmware_", "Something_"),
            "core setting": sync(MednafenValues={"ss.cart": "extram4"}),
            "other pad": sync(PortDevices={"0": "3dpad"}),
            "Reset": log("|    0,..", "|    0,.r"),
            "arcade button": log("||....|", "||.T..|"),
            "disc that isn't there": log("|    0,", "|    1,"),
        }
        assert rejected(good, ROM, console, 100, bytes([1]) + bios[1:]) and rejected(good, DISCS["SCD"], console, 100, bios)
        trays = [saturn.OPEN_TRAY, saturn.insert(0) | 1 << 12, saturn.OPEN_TRAY, saturn.insert(None)]
        buf = io.BytesIO()
        write_movie(buf, trays, ROM, console, bios)
        assert read_movie(buf.getvalue(), ROM, console, 100, bios) == trays
        with zipfile.ZipFile(buf) as movie:
            lines = movie.read("Input Log.txt").decode().split("\n")
        rest = "|" + "." * 13 + "|" * 11 + "....|"
        assert f"|    0,...!|............r{rest}" in lines and f"|   -1,...!|{'.' * 13}{rest}" in lines, lines
    elif kind == "SCD":
        region = {"US": 1, "EU": 2, "JP": 3}[console[4:]]
        bad |= {
            "no BIOS named": header(f"GEN_Firmware_CD_BIOS_{console[4:]}", "Something"),
            "other region": sync(Region=region % 3 + 1),
            "second pad": sync(ControlTypeRight=1),
            "region not stated": edit(good, "SyncSettings.json", lambda t: re.sub('"Region": [0-9], ', "", t)),
        }
        assert rejected(good, ROM, console, 100, bytes([1]) + bios[1:]) and rejected(good, data_disc(b"SEGADISCSYSTEM2"), console, 100, bios)
        assert rejected(good, DISCS["PCECD"], console, 100, bios)
        with zipfile.ZipFile(io.BytesIO(good)) as movie:
            assert "\n|..<.|........|\n|...>|........|\n" in movie.read("Input Log.txt").decode()
    elif c.needs_bios:
        bad |= {
            "no BIOS named": header("FirmwareSHA1", "Something"),
            "real save type": sync(OverrideSaveType=1),
            "sub-frame input": sync(SubframeInput=True),
            "clock start": sync(RTCInitialTime="2020-01-01T00:00:00"),
            "tilt": log("|    0,", "|    1,"),
        }
        # BizHawk ignores this one while a movie plays, and its default is true.
        assert read_movie(sync(SkipBios=True), ROM, console, 100, bios) == masks
        assert rejected(good, ROM, console, 100, b"other BIOS")
    elif c.platform == "GEN":
        bad |= {
            "six buttons": sync(UseSixButton=True),
            "second pad": sync(ControlTypeRight=1),
            "other region": sync(Region=2),
            "boot ROM": sync(LoadBIOS=True),
            "region not stated": edit(good, "SyncSettings.json", lambda t: t.replace('"Region": 1, ', "")),
            "merged groups": log("|..|", "|..."),
        }
    elif c.platform == "NDS":
        bad |= {
            "DSi": sync(UseDSi=True),
            "real BIOS": sync(UseRealBIOS=True),
            "recompiler": sync(EnableJIT=True),
            "no touch interpolation": sync(UseTouchInterpolation=False),
            "microphone": log("..|", "M.|"),
            "light sensor": log("  100,    0,", "  100,    1,"),
            "not a number": log("  128,", "  1 8,"),
            "below the screen": log("|    0,    0,", "|    0,  192,"),
        }
        # Drawing in another thread changes nothing.
        assert read_movie(sync(ThreadedRendering=True), ROM, console, 100, bios) == masks
        # Every place on the screen is its own input. Without a touch, the place means nothing.
        places = [touch(0, 0), touch(255, 191), touch(17, 100) | 1, 0]
        buf = io.BytesIO()
        write_movie(buf, places[:3] + [17 << 16 | 100 << 24], ROM, console)
        assert read_movie(buf.getvalue(), ROM, console, 100) == places
        try:
            write_movie(io.BytesIO(), [1 << 12 | 192 << 24], ROM, console)
        except ValueError:
            pass
        else:
            raise AssertionError("wrote a touch below the screen")
    elif swan:
        bad |= {
            "the other console": sync(Color=console == "WS"),
            "color not stated": edit(good, "SyncSettings.json", lambda t: re.sub('"Color": (true|false), ', "", t)),
            "other owner": sync(Name="Someone"),
            "real-time clock": sync(UseRealTime=True),
            "clock start": sync(InitialTime="2020-01-01T00:00:00"),
            "Rotate": log("|..|", "|.R|"),
        }
        with zipfile.ZipFile(io.BytesIO(good)) as movie:
            assert "\n|P.|...........|...........|\n" in movie.read("Input Log.txt").decode()
    elif c.platform in ("SMS", "GG"):
        with_fm = console == "SMS_JP"
        bad |= {
            "BIOS": sync(LoadBIOS=True),
            "other region": sync(Region=4),
            "region not stated": edit(good, "SyncSettings.json", lambda t: re.sub('"Region": [0-9], ', "", t)),
            "other sound chip": sync(SMSFMSoundChip=0 if with_fm else 1),
            "sound chip not stated": edit(good, "SyncSettings.json", lambda t: re.sub('"SMSFMSoundChip": [0-9], ', "", t)),
            "other second pad": sync(ControlTypeRight=0 if c.platform == "SMS" else 1),
            "Reset": log("|..", "|.r"),
        }
        with zipfile.ZipFile(io.BytesIO(good)) as movie:
            line = "|P..|......|......|" if c.platform == "SMS" else "|P.|.......|"
            assert f"\n{line}\n" in movie.read("Input Log.txt").decode()
    elif c.platform == "N64":
        bad |= {
            "recompiler": sync(CPUEmulation=1),
            "CPU not stated": edit(good, "SyncSettings.json", lambda t: t.replace('"CPUEmulation": 0, ', "")),
            "no second pad": sync(P2Controller=0),
            "digital stick": log("    0,    0,....", "    0,    0,U..."),
            "stick too far": log("    0,", "  128,"),
            "stick too far left": log("    0,", " -129,"),
            "odd number": log("    0,", "   +0,"),
        }
        # Every place of every stick is its own input. Buttons are the number that games get.
        places = [pads(n & 0xFF3F, n, -1 - n, 0, -1 - n, n) for n in range(-128, 128)] + [pads(0x8001, buttons2=0x4002)]
        assert pads() == 0 and len(set(places)) == 257
        buf = io.BytesIO()
        write_movie(buf, places, ROM, console, bios)
        assert read_movie(buf.getvalue(), ROM, console, 1000, bios) == places
        with zipfile.ZipFile(buf) as movie:
            lines = movie.read("Input Log.txt").decode().split("\n")
        assert f"|..|    0,    0,{'.' * 11}A...r..|    0,    0,{'.' * 10}B...l...|" in lines, lines[-3:]
        assert any(line.startswith("|..| -128,  127,") for line in lines)
    elif c.core == "TurboNyma":
        bad |= {
            "core setting": sync(MednafenValues={"pce.forcesgx": "1"}),
            "other pad": sync(PortDevices={"0": "mouse"}),
            "Reset": log("|..", "|.r"),
            "button III": log("...|", "3..|"),
            "6-button pad": log("|..|........", "|..|.......M"),
        }
        two, one = "!I" if console == "SGX" else "21"
        with zipfile.ZipFile(io.BytesIO(good)) as movie:
            lines = movie.read("Input Log.txt").decode().split("\n")
        idle = "|" + "." * 14
        assert f"|P.{f'|UDLRsR......{two}{one}' * 5}|" in lines and f"|..|{'.' * 12}{two}.{idle * 4}|" in lines
    elif c.platform == "NGP":
        bad |= {
            "other language": sync(MednafenValues={"ngp.language": "japanese"}),
            "Reset": log("|..", "|.r"),
        }
        with zipfile.ZipFile(io.BytesIO(good)) as movie:
            assert "\n|P.|UDLROAB|\n" in movie.read("Input Log.txt").decode()
    elif c.platform == "SNES":
        bad |= {
            "fast coprocessors": sync(FastCoprocessors=True),
            "other region": sync(RegionOverride=1 if console == "SNES_EU" else 2),
            "automatic region": sync(RegionOverride=0),
            "random RAM": sync(Entropy=1),
            "one pad": sync(RightPort=0),
            "real-time clock": sync(UseRealTime=True),
            "coprocessors not stated": edit(good, "SyncSettings.json", lambda t: t.replace('"FastCoprocessors": false, ', "")),
        }
    else:
        bad |= {
            "other console": sync(ConsoleMode=0x104),
            "official BIOS": sync(EnableBIOS=True),
            "real-time clock": sync(UseRealTime=True),
        }
    # A damaged movie is refused or reads the same. It never crashes the reader.
    for at in range(len(good)):
        damaged = good[:at] + bytes([good[at] ^ 1 << at % 8]) + good[at + 1:]
        assert rejected(damaged, ROM, console, 100, bios) or read_movie(damaged, ROM, console, 100, bios) == masks
        read_subtitles(damaged)
        rejected(good[:at], ROM, console, 100, bios)
    # BizHawk only ends lines at CR and LF.
    bad["two frames on one line"] = log("|\n|", "|\f|")
    for name, movie in bad.items():
        assert rejected(movie, ROM, console, 100, bios), f"accepted: {console} {name}"
    assert rejected(good, b"other rom", console, 100, bios)
    assert rejected(good, ROM, console, len(masks) - 1, bios)
print("bk2 rules hold")
