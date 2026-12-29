"""Make a movie of random input on both pads, and write the game's memory as it is 120 frames after its end.

n64_consoles.py <rom> <console> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import write_movie
from acekit.n64 import Nintendo64, pads

path, console, movie, memory = sys.argv[1:]
with open(path, "rb") as f:
    rom = f.read()
rng = random.Random(0xACE)
with Nintendo64(rom, console) as n64:
    start, finish, reset = 0x1000, 0x2000, 1 << 6

    def noise(count):
        return [rng.getrandbits(64) & n64.KEYS & ~reset for _ in range(count)]

    # In the end, record until the buffer is nearly full.
    inputs = [0] * 60 + noise(200) + [reset] + noise(150) + [n64.POWER] + noise(150)
    # Without the three buttons that put the stick in the middle.
    inputs += [finish, finish] + [0] * 60 + [start] + [mask & ~(finish | start) for mask in noise(60)]
    write_movie(movie, inputs, rom, console)
    n64.play(inputs)
    n64.frame(0, 120)
    with open(memory, "w") as f:
        # What RAM has, and not the CPU's data cache. BizHawk shows the same.
        f.write(n64.read(0xA0200000, 0x240).hex() + "\n")
    recorded, sums = n64.read(0xA0200100, 60), n64.read(0xA0200018, 4)
    assert recorded == bytes(mask >> 32 & 0xFF for mask in inputs[-60:]) and any(sums), (recorded.hex(), sums.hex())
