"""The Game Boys must really use the boot ROM they are given, and movies must name it."""

import sys

from acekit.bk2 import InvalidMovie, read_movie
from acekit.sameboy import GameBoy
from acekit.task import Task

task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    movie = f.read()


def fails(error, f, *args):
    try:
        f(*args)
    except error:
        return True
    return False


def mark(gb):
    return gb.read(0x8FA, 6)


def check(bios, console="CGB_E", data=movie):
    return read_movie(data, task.rom, console, task.max_frames, bios)


# The boot ROM covers the start of the cartridge until the game starts.
with task.open() as own, GameBoy(task.rom, "CGB_E") as builtin:
    assert mark(own) == b"0xACE!" and mark(builtin) == bytes(6)
    own.play(check(task.bios))
    assert mark(own) == task.rom[0x8FA:0x900]
    own.frame(own.POWER)
    assert mark(own) == b"0xACE!", "Power must start the boot ROM again"
# The first Game Boy has a shorter one.
with GameBoy(task.rom, "DMG_B", bytes(256)) as gb:
    assert gb.read(0, 256) == bytes(256)

assert fails(InvalidMovie, check, None)
assert fails(InvalidMovie, check, bytes([task.bios[0] ^ 1]) + task.bios[1:])
assert fails(InvalidMovie, check, task.bios[:256], "DMG_B")
for console, size in (("CGB_E", 256), ("DMG_B", 2304), ("CGB_E", 0)):
    assert fails(ValueError, GameBoy, task.rom, console, bytes(size))
