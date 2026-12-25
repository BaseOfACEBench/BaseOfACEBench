"""Properties of the SNES library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.snes import SA1, Snes
from acekit.task import Task

COMBO, ON_DONE, PAYLOAD = 0x003100, 0x003120, 0x400500
RESET, POWER = 1 << 24, 1 << 25


def everything(snes):
    ram = snes.read(0x7E0000, 0x2000), snes.read(0x003000, 0x800), snes.read(0x400000, 0x2000)
    return ram, snes.registers(), snes.pixels(), snes.audio(), snes.nanoseconds


task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)

# Following every instruction must not change what the console does.
with Snes(task.rom) as plain, Snes(task.rom, trace=True) as traced:
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()

# Both processors are followed. The game runs on the SA-1.
with Snes(task.rom, trace=True) as traced:
    traced.frame(0, 60)
    seen = traced.trace(65536)
    assert any(a & SA1 for a in seen) and any(not a & SA1 for a in seen)

    state = traced.save_state()
    traced.frame(0xFFF, 5)
    after = everything(traced)
    traced.load_state(state)
    traced.frame(0xFFF, 5)
    assert everything(traced) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with Snes(task.rom) as snes:
    snes.play(inputs[:420])

    def rest(masks):
        snes.play(masks)
        return everything(snes)

    waits = [forked(rest, inputs[420:]), forked(rest, [0xFF] * 80)]
    mine = rest(inputs[420:])
    first, second = (wait() for wait in waits)
    assert first == mine != second, "copies affected each other"

# Watches: the SA-1 overwrites the hijacked pointer, runs the loader from its internal RAM,
# and then the payload from cartridge RAM.
with Snes(task.rom) as snes:
    snes.watch_write(ON_DONE)
    snes.watch_exec(COMBO)
    snes.watch_exec(PAYLOAD)
    snes.play(inputs)
    snes.frame()
    hits = snes.hits()
    write = [h for h in hits if h.kind == "write" and h.addr == ON_DONE][-1]
    assert write.on_sa1 and write.sa1_x == ON_DONE - COMBO and write.sa1_pc >= 0x8000, write
    assert [h.addr for h in hits if h.kind == "exec"][:2] == [COMBO, PAYLOAD]
    assert all(h.on_sa1 and h.sa1_pc == h.addr for h in hits if h.kind == "exec")

# RAM has several addresses, and survives Reset but not Power.
with Snes(task.rom) as snes:
    snes.frame(0, 60)
    snes.write(0x7E1000, b"KEEP")
    assert snes.read(0x001000, 4) == snes.read(0x801000, 4) == b"KEEP"
    snes.write(0x006800, b"CART")  # The window starts at the beginning of cartridge RAM.
    assert snes.read(0x400800, 4) == b"CART"
    assert snes.read(0x008000, 64) == snes.read(0xC00000, 64) == task.rom[:64], "ROM can't be read"
    snes.frame(RESET)
    snes.frame(0, 60)
    assert snes.read(0x7E1000, 4) == b"KEEP" and snes.read(0x400800, 4) == b"CART"
    snes.frame(POWER)
    assert snes.read(0x7E1000, 4) == bytes(4)
print("both processors, tracing, states, copies, watches and resets hold")
