"""Make a movie of random input that also changes the disc, and write RAM as it is 120 frames after its end.

pcecd_discs.py <task> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import write_movie
from acekit.pce import CLOSE_TRAY, OPEN_TRAY, PcEngine, insert
from acekit.task import Task

task, movie, memory = Task.load(sys.argv[1]), *sys.argv[2:]
rng = random.Random(0xACE)
with PcEngine(task.rom, task.console, bios=task.bios) as pce:
    def noise(count):
        return [rng.randrange(pce.KEYS + 1) for _ in range(count)]

    # Without a disc, the System Card finds nothing, and with it the game starts again.
    start, finish = 0x100, 0x200
    empty = [OPEN_TRAY] + [0] * 30 + [insert(None)] + [pce.POWER] + [0] * 200
    full = [OPEN_TRAY] + [0] * 30 + [insert(0)] + [pce.POWER] + [0] * 300
    inputs = [0] * 300 + noise(100) + empty
    pce.play(inputs)
    assert pce.registers()["mpr2"] != 0x80, "the game started without a disc"
    pce.play(full)
    assert pce.registers()["mpr2"] == 0x80 and pce.read(0x4000, 8) == bytes.fromhex("78d4d8a9ff5301a9")
    more = [start] + [mask & ~finish for mask in noise(31)]
    pce.play(more)
    pce.frame(0, 120)
    write_movie(movie, inputs + full + more, task.rom, task.console, task.bios)
    with open(memory, "w") as f:
        f.write(pce.read(0x2000, 0x4000).hex() + "\n")
    assert pce.read(0x2200, 31) == bytes(mask & 0xFF for mask in more[-31:])

    # A write watch, and the CD's own RAM.
    pce.watch_write(0x5000)
    pce.write(0x5000, b"ACE")
    pce.frame()
    assert pce.read(0x5000, 3) == b"ACE" and not pce.hits()

for wrong, reason in ((bytes(0x40000), "not a System Card"),
                      (bytes(int(f"{b:08b}"[::-1], 2) for b in task.bios), "in reverse")):
    try:
        PcEngine(task.rom, task.console, bios=wrong).close()
        raise SystemExit("a wrong System Card was accepted")
    except ValueError as e:
        assert reason in str(e), e
assert CLOSE_TRAY == insert(0)
print("the tray, the discs and the System Card work")
