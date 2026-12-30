"""Properties of the Sega CD library that grading and rendering rely on. Also makes a movie of random input that changes the
disc, and writes work RAM as it is 120 frames after its end.

test_segacd.py <task> <solution's movie> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import read_movie, write_movie
from acekit.genesis import NEXT_DISC, PREVIOUS_DISC, SegaCd
from acekit.grade import forked
from acekit.task import Task

RAM, COMBO, ON_DONE, PAYLOAD, GAME = 0xFF0000, 0xFF0100, 0xFF0140, 0xFF8000, 0xFFA000
SHARED = 0x200000
RESET, A, START = 0x100, 0x40, 0x80

task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)


def start(**more):
    return SegaCd(task.rom, task.bios, task.console, **more)


def everything(scd):
    return scd.read(RAM, 0x10000), scd.read(SHARED, 0x4000), scd.registers(), scd.pixels(), scd.audio(), scd.nanoseconds


# Following every instruction must not change what the console does. This also has two consoles open at once.
with start() as plain, start(trace=True) as traced:
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    # Only the first processor is in the trace. The second one's program is at low addresses.
    assert not plain.trace() and all(GAME <= pc or pc >> 8 == PAYLOAD >> 8 for pc in traced.trace(1000))

    state = plain.save_state()
    plain.frame(0xFF, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(0xFF, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, also while it reads the disc, and leave the original alone.
for before in (15, 420):
    with start() as scd, start() as alone:
        scd.play(inputs[:before])
        alone.play(inputs[:before])

        def rest(masks):
            scd.play(masks)
            return everything(scd)

        same, other = inputs[before:], [0xFF] * 300
        waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
        mine = rest(same)
        alone.play(same)
        first, second, third = (wait() for wait in waits)
        assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer.
with start() as scd:
    scd.watch_write(ON_DONE)
    scd.watch_exec(PAYLOAD)
    scd.play(inputs)
    scd.frame()
    hits = scd.hits()
    assert {h.kind for h in hits} == {"write", "exec"} and hits[-1].addr == PAYLOAD == hits[-1].pc
    assert ON_DONE in [h.addr for h in hits if h.kind == "write"]

# The RAM that both processors share has what the disc had. A payload there counts too.
with start() as scd:
    scd.frame(0, 100)
    assert scd.read(SHARED, 14) == b"SEGADISCSYSTEM" and scd.registers()["pc"] >= GAME
    code = b"\x4e\x71" * 31 + b"\x60\xfe"
    scd.write(SHARED + 0x1000, code)
    scd.write(ON_DONE, (SHARED + 0x1000).to_bytes(4, "big"))
    scd.watch_payload(SHARED + 0x1000, code)
    scd.play([START, 0, A, 0, 0])
    assert scd.payload_entered()

# Without a disc, the console can't start the game. It starts from the top with Power, and the disc comes back.
rng = random.Random(0xACE)
with start() as scd:
    noise = [rng.randrange(0x100) for _ in range(300)]
    empty = [PREVIOUS_DISC] * 5 + [0, scd.POWER] + [0] * 100
    full = [NEXT_DISC] * 5 + [0, scd.POWER] + [0] * 100
    first = [0] * 100 + noise + [RESET] + [0] * 60
    scd.play(first + empty)
    assert scd.registers()["pc"] < 0x20000, "the game started without a disc"
    scd.play(full)
    assert scd.registers()["pc"] >= GAME, "the game didn't start again"
    last = [START] + [mask if mask != A else 0 for mask in noise[:63]]
    scd.play(last)
    write_movie(sys.argv[3], first + empty + full + last, task.rom, task.console, task.bios)
    scd.frame(0, 120)
    assert scd.read(COMBO, 63) == bytes(last[1:])
    with open(sys.argv[4], "w") as f:
        f.write(scd.read(RAM, 0x10000).hex() + "\n")
print("tracing, states, copies, watches, shared RAM and disc changes hold")
