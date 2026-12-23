import sys

from acekit.bk2 import read_movie
from acekit.mgba import GameBoyAdvance
from acekit.task import Task

task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)
with (GameBoyAdvance(task.rom, task.bios) as plain,
      GameBoyAdvance(task.rom, task.bios, trace=True) as traced):
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        for addr, size in ((0x02000000, 0x40000), (0x03000000, 0x8000), (0x04000000, 0x60)):
            assert plain.read(addr, size) == traced.read(addr, size), f"differs at frame {n}"
        assert plain.nanoseconds == traced.nanoseconds, f"timing differs at frame {n}"

    assert not plain.trace() and traced.trace()
    state = plain.save_state()
    plain.frame(0, 5)
    after = plain.read(0x03000000, 0x8000)
    plain.load_state(state)
    plain.frame(0, 5)
    assert plain.read(0x03000000, 0x8000) == after, "loading a state changed the outcome"

# Watches: the overflow writes the hijacked pointer at 0x03000140.
with GameBoyAdvance(task.rom, task.bios) as gba:
    gba.watch_write(0x03000140)
    gba.watch_exec(0x02000000)
    gba.play(inputs)
    gba.frame()
    hits = gba.hits()
    assert {h.kind for h in hits} == {"write", "exec"} and hits[-1].addr == 0x02000000
print("tracing, states and watches hold")
