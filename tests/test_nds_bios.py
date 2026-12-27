"""The DS must really use the BIOS files it is given, and keep them when it loads a state."""

import io
import sys

from acekit.bk2 import InvalidMovie, read_movie, write_movie
from acekit.nds import NintendoDS
from acekit.task import Task

task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    movie = f.read()
inputs = read_movie(movie, task.rom, task.console, task.max_frames, task.bios)


def mark(nds):
    """Of the ARM9's BIOS. Only code in the ARM7's BIOS can read that one."""
    return nds.read(0xFFFF0FF0, 16)


def fails(error, f, *args):
    try:
        f(*args)
    except error:
        return True
    return False


with task.open() as real, NintendoDS(task.rom) as builtin:
    assert mark(real) == b"BaseOfACE test 9" and mark(builtin) == bytes(16)
    real.play(inputs[:100])
    state = real.save_state()
    real.play(inputs[100:])
    after = real.read(0x02000000, 0x400000)
    real.load_state(state)
    assert mark(real) == b"BaseOfACE test 9"
    real.play(inputs[100:])
    assert real.read(0x02000000, 0x400000) == after, "loading a state changed the outcome"

# Each file counts, and the task's machine must be the movie's.
for at in (0, 0x1000, 0x5000):
    other = bytearray(task.bios)
    other[at] ^= 1
    assert fails(InvalidMovie, read_movie, movie, task.rom, task.console, task.max_frames, bytes(other))
assert fails(InvalidMovie, read_movie, movie, task.rom, task.console, task.max_frames)
assert fails(Exception, NintendoDS, task.rom, task.bios[:-1])
# Starting through the firmware is another machine, which needs the original files.
assert fails(InvalidMovie, read_movie, movie, task.rom, task.console, task.max_frames, task.bios, True)
assert fails(Exception, lambda: NintendoDS(task.rom, task.bios, boot_firmware=True))
through = io.BytesIO()
write_movie(through, inputs, task.rom, task.console, task.bios, boot_firmware=True)
through = through.getvalue()
assert read_movie(through, task.rom, task.console, task.max_frames, task.bios, True) == inputs
assert fails(InvalidMovie, read_movie, through, task.rom, task.console, task.max_frames, task.bios)

# An encrypted game needs the original BIOS.
encrypted = bytearray(task.rom) + bytes(0x4000)
encrypted[0x20:0x24] = (0x4000).to_bytes(4, "little")
assert fails(Exception, NintendoDS, bytes(encrypted)) and fails(Exception, NintendoDS, bytes(encrypted), task.bios)
encrypted[0x4000:0x4008] = bytes.fromhex("ffdeffe7") * 2
with NintendoDS(bytes(encrypted), task.bios):
    pass
