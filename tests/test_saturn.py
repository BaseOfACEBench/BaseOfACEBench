"""Properties of the Saturn library that grading and rendering rely on. Also makes a movie of random input that changes the
disc, and writes fast RAM as it is 120 frames after its end.

test_saturn.py <task> <solution's movie> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import CONSOLES, read_movie, write_movie
from acekit.grade import forked
from acekit.saturn import OPEN_TRAY, Saturn, insert
from acekit.task import Task

RAM, SIZE, JOY, COMBO, ON_DONE, PAYLOAD = 0x06000000, 0x30000, 0x06010000, 0x06010100, 0x06010140, 0x060FFF00

task = Task.load(sys.argv[1])
L, R = (CONSOLES[task.console].mask(name) for name in "lr")
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)


def start(**more):
    return Saturn(task.rom, task.bios, task.console, **more)


def everything(sat):
    return sat.read(RAM, SIZE), sat.registers(), sat.pixels(), sat.audio(), sat.nanoseconds


# Following every instruction must not change what the console does. This also has two consoles open at once.
with start() as plain, start(trace=True) as traced:
    for n, mask in enumerate(inputs[:480] + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        if n % 10 == 0 or n > 400:
            assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()

    state = plain.save_state()
    plain.frame(0xFF, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(0xFF, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, also while it reads the disc, and leave the original alone.
for before in (30, 420):
    with start() as sat, start() as alone:
        sat.play(inputs[:before])
        alone.play(inputs[:before])

        def rest(masks):
            sat.play(masks)
            return everything(sat)

        same, other = inputs[before:480], [0xFF] * 200
        waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
        mine = rest(same)
        alone.play(same)
        first, second, third = (wait() for wait in waits)
        assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, and the hit names the instruction.
with start() as sat:
    sat.watch_write(0x20000000 | ON_DONE)
    sat.watch_exec(PAYLOAD)
    sat.play(inputs)
    sat.frame()
    hits = sat.hits()
    write = [h for h in hits if h.kind == "write"][-1]
    assert write.addr == ON_DONE and sat.read(write.pc, 2) == b"\x28\x00" and write.r8 == ON_DONE, write  # mov.b r0, @r8
    assert hits[-1].addr == hits[-1].pc == PAYLOAD and write.cpu == hits[-1].cpu == 0, hits[-1]

# Each button is where it should be. RAM is the same at each of its places, and doesn't survive Power.
with start() as sat:
    sat.frame(0, 380)
    for bit in range(13):
        if 1 << bit == R:
            continue
        sat.frame(1 << bit, 3)
        held = int.from_bytes(sat.read(JOY, 2), "big")
        want = 1 << bit if bit < 8 else {8: 0x800, 9: 0x1000, 10: 0x2000, 11: 0x4000}[bit]
        assert held & 0xF8FF == want, (bit, hex(held))
        sat.frame(0, 3)
    sat.write(0x06080000, b"KEEP")
    assert sat.read(0x26080000, 4) == sat.read(0x07F80000, 4) == b"KEEP"
    sat.frame(sat.POWER)
    assert sat.read(0x06080000, 4) == bytes(4)

# Hits and traces tell the two processors apart. The first one turns on the second, which starts with the BIOS too.
bios_start = int.from_bytes(task.bios[:4], "big") & 0x07FFFFFF
with start(trace=True) as sat:
    sat.frame(0, 400)
    sat.watch_exec(bios_start)
    # Over the loop that waits for the picture: write 2 to the console's command register, then do nothing.
    stub = bytes.fromhex("0009" * 8 + "d102 e002 2100 affe 0009 0009 2010001f")
    sat.write(sat.read(0x06002E20, 0x200).find(bytes.fromhex("d111 6011 c808")) + 0x06002E20, stub)
    sat.frame(0, 3)
    hits = sat.hits()
    assert hits and all(hit.cpu == 1 and hit.pc == bios_start for hit in hits), hits
    assert {addr & 1 for addr in sat.trace()} == {0, 1}

# Without a disc, the console can't start the game. It starts from the top with Power, and the disc comes back.
rng = random.Random(0xACE)
with start() as sat:
    noise = [rng.randrange(1 << 26) for _ in range(150)]
    empty = [OPEN_TRAY] + [0] * 30 + [insert(None), sat.POWER] + [0] * 300
    full = [OPEN_TRAY] + [0] * 30 + [insert(0), sat.POWER] + [0] * 380
    first = [0] * 380 + noise
    sat.play(first + empty)
    assert sat.read(0x06002000, 4) != b"SEGA", "the game started without a disc"
    sat.play(full)
    assert sat.read(0x06002000, 4) == b"SEGA", "the game didn't start again"
    last = [R] + [mask & ~L for mask in noise[:63]]
    sat.play(last)
    write_movie(sys.argv[3], first + empty + full + last, task.rom, task.console, task.bios)
    sat.frame(0, 120)
    assert sat.read(COMBO, 63) == bytes(mask & 0xFF for mask in last[1:])
    with open(sys.argv[4], "w") as f:
        f.write(sat.read(RAM, SIZE).hex() + "\n")
print("tracing, states, copies, watches, both processors, buttons and disc changes hold")
