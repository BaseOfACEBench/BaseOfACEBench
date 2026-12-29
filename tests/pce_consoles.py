"""Make a movie of random input on five pads, and write all of RAM as it is 120 frames after its end.

pce_consoles.py <rom> <console> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import write_movie
from acekit.pce import PcEngine

path, console, movie, memory = sys.argv[1:]
with open(path, "rb") as f:
    rom = f.read()
rng = random.Random(0xACE)
with PcEngine(rom, console) as pce:
    def noise(count):
        return [rng.randrange(pce.KEYS + 1) for _ in range(count)]

    # In the end, record until the buffer is nearly full.
    start, finish = 0x100, 0x200
    inputs = [0] * 60 + noise(300) + [pce.POWER] + noise(200) + [finish, finish] + [0] * 60 + [start]
    inputs += [mask & ~finish for mask in noise(31)]
    write_movie(movie, inputs, rom, console)
    pce.play(inputs)
    pce.frame(0, 120)
    with open(memory, "w") as f:
        # Two of the four parts that a SuperGrafx has. On the others, the second is the first again.
        f.write(pce.read(0x2000, 0x4000).hex() + "\n")
    recorded, sums = pce.read(0x4000 if console == "SGX" else 0x2200, 31), pce.read(0x2002, 3)
    assert recorded == bytes(mask & 0xFF for mask in inputs[-31:]) and all(sums), (recorded.hex(), sums.hex())
