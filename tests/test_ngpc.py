"""Properties of the Neo Geo Pocket Color library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.ngpc import NeoGeoPocket
from acekit.task import Task

RAM, JOY, COMBO, ON_DONE, PAYLOAD = 0x4000, 0x4000, 0x4100, 0x4120, 0x5000
OPTION = 0x40

task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)


def everything(ngp):
    return ngp.read(RAM, 0x8000), ngp.registers(), ngp.pixels(), ngp.audio(), ngp.nanoseconds


def refused(rom):
    try:
        NeoGeoPocket(rom).close()
    except ValueError:
        return True
    return False


# Following every instruction must not change what the console does. This also has two consoles open at once.
with NeoGeoPocket(task.rom) as plain, NeoGeoPocket(task.rom, trace=True) as traced:
    assert len(plain.pixels()) == plain.WIDTH * plain.HEIGHT * 4
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()
    # A frame has 199 lines of 515 clocks, one more than FPS says.
    assert abs(plain.nanoseconds * plain.CLOCK / 10**9 / 515 / 199 - plain.frames) < 1, plain.nanoseconds

    state = plain.save_state()
    plain.frame(0x7F, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(0x7F, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with NeoGeoPocket(task.rom) as ngp, NeoGeoPocket(task.rom) as alone:
    ngp.play(inputs[:420])
    alone.play(inputs[:420])

    def rest(masks):
        ngp.play(masks)
        return everything(ngp)

    same, other = inputs[420:], [0x3F] * 300
    waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
    mine = rest(same)
    alone.play(same)
    first, second, third = (wait() for wait in waits)
    assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, and the hit names the instruction.
with NeoGeoPocket(task.rom) as ngp:
    ngp.watch_write(ON_DONE)
    ngp.watch_exec(PAYLOAD)
    ngp.watch_exec(COMBO)
    ngp.play(inputs)
    ngp.frame()
    hits = ngp.hits()
    write = [h for h in hits if h.kind == "write"][-1]
    assert write.addr == ON_DONE and ngp.read(write.pc, 3) == b"\xf5\xf8\x41", write  # ld (xiz+), a
    loader, payload = ([h for h in hits if h.kind == "exec" and h.addr == a][0] for a in (COMBO, PAYLOAD))
    assert loader.pc == COMBO and payload.pc == PAYLOAD, (loader, payload)
    assert payload.xiy == PAYLOAD + 64 and payload.xsp == 0x6C00, payload

# What the console reads, for each button. RAM doesn't survive Power.
with NeoGeoPocket(task.rom) as ngp:
    ngp.frame(0, 60)
    for bit in range(7):
        ngp.frame(1 << bit, 2)
        assert ngp.read(JOY) == bytes([1 << bit]), bit
        ngp.frame(0, 2)
    ngp.write(0x5E00, b"KEEP")
    ngp.frame(0, 2)
    assert ngp.read(0x5E00, 4) == b"KEEP" and ngp.read(0x200000, 9) == b"COPYRIGHT"
    ngp.frame(ngp.POWER)
    ngp.frame(0, 60)
    assert ngp.read(0x5E00, 4) == bytes(4)

# The whole picture is blue until the recording starts, and then red.
with NeoGeoPocket(task.rom) as ngp:
    for frames, mask, want in ((60, 0, b"\xff\0\0"), (1, OPTION, None), (5, 0, b"\0\0\xff")):
        ngp.frame(mask, frames)
        colors = {ngp.pixels()[i:i + 3] for i in range(0, len(ngp.pixels()), 4)}
        assert not want or len(colors) == 1 and all((a > 200) == (b > 0) for a, b in zip(*colors, want)), colors

assert refused(b"") and refused(bytes(5 << 20))
print("tracing, states, copies, watches, buttons and memory hold")
