"""build_disc.py <program.bin> <address> <folder> [region] [security code]: put a Sega CD program on a disc.

The program runs at that address of the first processor's RAM. The disc has a data track and an audio track. Makes
game.cue and its two .bin files. A real BIOS only starts a disc that has Sega's own code at the start, so without that,
this disc is only for our own BIOS.
"""
import pathlib
import struct
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2]))
from mode1 import sectors, tone

START, FIRST = 0x200, 0xFF0000  # Where the first program is on the disc and in RAM.

program, address, folder = pathlib.Path(sys.argv[1]).read_bytes(), int(sys.argv[2], 0), pathlib.Path(sys.argv[3])
region = sys.argv[4] if len(sys.argv) > 4 else "U"
security = pathlib.Path(sys.argv[5]).read_bytes() if len(sys.argv) > 5 else struct.pack(">HH", 0x6000, 0x582).ljust(0x584, b"\0")

# Copy the program to its place, and start it.
high, low = address >> 16, address & 0xFFFF
mover = struct.pack(
    ">15H",
    0x46FC, 0x2700,                 # move.w #0x2700, sr (interrupts off)
    0x41FA, 0x0018,                 # lea program(pc), a0
    0x43F9, high, low,              # lea address, a1
    0x303C, len(program) // 2 - 1,  # move.w #words - 1, d0
    0x32D8,                         # loop: move.w (a0)+, (a1)+
    0x51C8, 0xFFFC,                 # dbra d0, loop
    0x4EF9, high, low)              # jmp address
first = security + mover + program
size = 0x3000
assert len(first) <= 0x600 + size

# The second processor's program, for a real BIOS: a header, and routines that do nothing.
second = b"MAIN       \0" + struct.pack(">HHLLLL", 0x0100, 0, 0, 0x100, 0x20, 0)
second += struct.pack(">5H", 0x0A, 0x0A, 0x0A, 0x0A, 0) + b"\x4e\x75"

head = b"SEGADISCSYSTEM  " + b"OVERRUN    \0" + struct.pack(">HH", 0x0100, 1) + b"OVERRUN    \0" + bytes(4)
head += struct.pack(">8L", 0x800, size, 0, 0, 0x800 + size, 0x800, 0, 0)
head = head.ljust(0x100, b" ")
head += b"SEGA GENESIS    (C)ACE  2026.DEC" + b"OVERRUN".ljust(48) * 2 + b"GM 00000000-00  J".ljust(0x70)
head += region.encode().ljust(0x10)
assert len(head) == START

data = (head + first).ljust(0x800 + size, b"\0") + second.ljust(0x800, b"\0")
# Drives read ahead, so data can't be at the very end.
(folder / "game (Track 1).bin").write_bytes(sectors(data.ljust(600 * 2048, b"\0")))
(folder / "game (Track 2).bin").write_bytes(tone(300))
(folder / "game.cue").write_text(
    'FILE "game (Track 1).bin" BINARY\n  TRACK 01 MODE1/2352\n    INDEX 01 00:00:00\n'
    'FILE "game (Track 2).bin" BINARY\n  TRACK 02 AUDIO\n    PREGAP 00:02:00\n    INDEX 01 00:00:00\n')
