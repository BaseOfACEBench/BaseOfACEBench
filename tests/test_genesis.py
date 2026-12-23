"""Properties of the Genesis library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie
from acekit.genesis import Genesis
from acekit.grade import forked
from acekit.task import Task

RAM, RAM_SIZE, COMBO, ON_DONE, PAYLOAD = 0xFF0000, 0x10000, 0xFF0100, 0xFF0140, 0xFF8000
RESET, POWER = 0x100, 0x200


def everything(gen):
    return gen.read(RAM, RAM_SIZE), gen.registers(), gen.pixels(), gen.audio(), gen.nanoseconds


task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)

# Following every instruction must not change what the console does. This also has two
# consoles open at once, which share an address range.
with Genesis(task.rom) as plain, Genesis(task.rom, trace=True) as traced:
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
with Genesis(task.rom) as gen, Genesis(task.rom) as alone:
    gen.play(inputs[:420])
    alone.play(inputs[:420])

    def rest(masks):
        for mask in masks:
            gen.frame(mask)
        return everything(gen)

    same, other = inputs[420:], [0xFF] * 300
    waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
    mine = rest(same)
    alone.play(same)
    first, second, third = (wait() for wait in waits)
    assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer.
with Genesis(task.rom) as gen:
    gen.watch_write(ON_DONE)
    gen.watch_exec(PAYLOAD)
    gen.play(inputs)
    gen.frame()
    hits = gen.hits()
    assert {h.kind for h in hits} == {"write", "exec"} and hits[-1].addr == PAYLOAD == hits[-1].pc
    assert ON_DONE in [h.addr for h in hits if h.kind == "write"]

# Work RAM is the same memory at $E00000 and $FF0000, and survives Reset but not Power.
with Genesis(task.rom) as gen:
    gen.frame(0, 60)
    gen.write(0xFFC000, b"KEEP")
    assert gen.read(0xE0C000, 4) == b"KEEP"
    gen.frame(RESET)
    gen.frame(0, 60)
    assert gen.read(0xFFC000, 4) == b"KEEP"
    gen.frame(POWER)
    assert gen.read(0xFFC000, 4) == bytes(4)
print("tracing, states, copies, watches and resets hold")
