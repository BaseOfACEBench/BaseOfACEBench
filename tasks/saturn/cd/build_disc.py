"""build_disc.py <program.bin> <folder> [region] [security code]: put a Saturn program for $06002E20 on a disc.

The disc has a data track and an audio track. Makes game.cue and its two .bin files. A real BIOS only starts a disc that
has Sega's own code at the start, so without that, this disc is only for our own BIOS. Emulators need it too to tell the
region: without it, they take the disc as Japanese.
"""
import pathlib
import struct
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2]))
from mode1 import sectors, tone

REGIONS = {"J": b"For JAPAN.", "U": b"For USA and CANADA.", "E": b"For EUROPE."}

program, folder = pathlib.Path(sys.argv[1]).read_bytes(), pathlib.Path(sys.argv[2])
region = sys.argv[3] if len(sys.argv) > 3 else "J"
# Without Sega's code, jump over its place.
security = pathlib.Path(sys.argv[4]).read_bytes() if len(sys.argv) > 4 else struct.pack(">HH", 0xA67E, 9).ljust(0xD00, b"\0")
assert len(security) == 0xD00

head = b"SEGA SEGASATURN SEGA ENTERPRISES" + b"ACE-0001  V1.00020261230CD-1/1  " + region.encode().ljust(16) + b"J".ljust(16)
head += b"OVERRUN".ljust(112) + bytes(16)
start = 0xE20 + len(program)
head += struct.pack(">8L", start, 0, 0, 0, 0x06010000, 0, 0, 0)
assert len(head) == 0x100
area = struct.pack(">HH", 0xA00E, 9) + REGIONS[region].ljust(28)
boot = (head + security + area + program).ljust(16 * 2048, b"\0")
assert len(boot) == 16 * 2048


def both(form, value):
    """A number in both byte orders, as ISO 9660 has them."""
    return struct.pack("<" + form, value) + struct.pack(">" + form, value)


def record(name, block, size, folder=False):
    entry = both("I", block) + both("I", size) + bytes([126, 1, 1, 0, 0, 0, 0, 2 if folder else 0, 0, 0])
    entry += both("H", 1) + bytes([len(name)]) + name + b"\0" * (~len(name) & 1)
    return bytes([len(entry) + 2, 0]) + entry


# The real BIOS loads the first file to the address in the header before it starts the program. This one is only text.
PATHS, ROOT, FILE = 18, 20, 21
text = b"BaseOfACEBench"
root = record(b"\0", ROOT, 2048, True) + record(b"\1", ROOT, 2048, True) + record(b"0.BIN;1", FILE, 2048)
volume = b"\1CD001\1\0" + b"SEGA SEGASATURN".ljust(32) + b"OVERRUN".ljust(32) + bytes(8) + both("I", 22) + bytes(32)
volume += both("H", 1) * 2 + both("H", 2048) + both("I", 10)
volume += struct.pack("<2I", PATHS, 0) + struct.pack(">2I", PATHS + 1, 0) + record(b"\0", ROOT, 2048, True)
volume += b" " * 623 + b"0" * 16 + b"\0" + (b"0" * 16 + b"\0") * 3 + b"\1"
blocks = [volume, b"\xffCD001\1", struct.pack("<BBIH2x", 1, 0, ROOT, 1), struct.pack(">BBIH2x", 1, 0, ROOT, 1), root, text]
data = boot + b"".join(block.ljust(2048, b"\0") for block in blocks)
# Drives read ahead, so data can't be at the very end.
(folder / "game (Track 1).bin").write_bytes(sectors(data.ljust(600 * 2048, b"\0")))
(folder / "game (Track 2).bin").write_bytes(tone(300))
(folder / "game.cue").write_text(
    'FILE "game (Track 1).bin" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n'
    'FILE "game (Track 2).bin" BINARY\n  TRACK 02 AUDIO\n    PREGAP 00:02:00\n    INDEX 01 00:00:00\n')
