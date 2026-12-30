"""Make a movie of random input, and write all of RAM as it is 120 frames after its end.

ngpc_consoles.py <rom> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import write_movie
from acekit.ngpc import NeoGeoPocket

path, movie, memory = sys.argv[1:]
with open(path, "rb") as f:
    rom = f.read()
rng = random.Random(0xACE)
OPTION = 0x40
with NeoGeoPocket(rom) as ngp:
    def noise(count):
        return [rng.randrange(OPTION) for _ in range(count)]

    # In the end, record until the buffer is nearly full.
    inputs = [0] * 60 + noise(300) + [OPTION] + noise(20) + [ngp.POWER] + noise(200) + [OPTION] + noise(62)
    write_movie(movie, inputs, rom, "NGPC")
    ngp.play(inputs)
    ngp.frame(0, 120)
    with open(memory, "w") as f:
        f.write(ngp.read(0x4000, 0x4000).hex() + "\n")
    want = bytes((a & 15) << 4 | b & 15 for a, b in zip(inputs[-62::2], inputs[-61::2]))
    assert ngp.read(0x4100, 31) == want, (ngp.read(0x4100, 31).hex(), want.hex())
