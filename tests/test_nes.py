"""Properties of the NES library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.nes import Nes
from acekit.task import Task

COMBO, ON_DONE, PAYLOAD = 0x0300, 0x0320, 0x0500
RESET, POWER = 0x10000, 0x20000


def everything(nes):
    return nes.read(0, 0x800), nes.registers(), nes.pixels(), nes.audio(), nes.nanoseconds


task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)

# Following every instruction must not change what the console does.
with Nes(task.rom) as plain, Nes(task.rom, trace=True) as traced:
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()

    state = plain.save_state()
    plain.frame(0xFF, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(0xFF, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with Nes(task.rom) as nes:
    nes.play(inputs[:420])

    def rest(masks):
        nes.play(masks)
        return everything(nes)

    waits = [forked(rest, inputs[420:]), forked(rest, [0xFF] * 80)]
    mine = rest(inputs[420:])
    first, second = (wait() for wait in waits)
    assert first == mine != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, and the hit names the instruction.
with Nes(task.rom) as nes:
    nes.watch_write(ON_DONE)
    nes.watch_exec(PAYLOAD)
    nes.watch_exec(COMBO + 2)  # The loader's JSR, so the stack pointer is known.
    nes.watch_write(0x01FC)  # That JSR pushes here.
    nes.play(inputs)
    nes.frame()
    hits = nes.hits()
    assert ON_DONE in [h.addr for h in hits if h.kind == "write"]
    assert PAYLOAD in [h.addr for h in hits if h.kind == "exec"]
    loader = [h for h in hits if h.kind == "exec" and h.addr == COMBO + 2]
    assert len(loader) == 64 and {h.pc for h in loader} == {COMBO + 2}
    pushes = [h for h in hits if h.kind == "write" and h.pc == COMBO + 2]
    top = loader[0].sp + 0x100
    assert bool(pushes) == (0x01FC in (top, top - 1)), (hex(top), pushes[:2])
    before = [h for h in hits if h.kind == "write" and h.addr == ON_DONE][-1]
    assert before.x == ON_DONE - COMBO and before.pc >= 0xC000, before

# Both pads work, work RAM repeats, and it survives Reset but not Power.
with Nes(task.rom) as nes:
    nes.frame(0, 60)
    nes.write(0x0600, b"KEEP")
    assert nes.read(0x1E00, 4) == b"KEEP"
    nes.frame(RESET)
    nes.frame(0, 60)
    assert nes.read(0x0600, 4) == b"KEEP"
    nes.frame(POWER)
    assert nes.read(0x0600, 4) == b"\xff" * 4
print("tracing, states, copies, watches and resets hold")
