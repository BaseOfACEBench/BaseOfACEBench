"""Make a movie of random input on both pads, and write the game's memory as it is 120 frames after its end.

snes_consoles.py <rom> <console> <address> <size> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import write_movie
from acekit.snes import Snes

path, console, address, size, movie, memory = sys.argv[1:]
with open(path, "rb") as f:
    rom = f.read()
rng = random.Random(0xACE)
RESET = 1 << 24


def noise(count):
    return [rng.getrandbits(24) for _ in range(count)]


inputs = [0] * 60 + noise(200) + [RESET] + noise(150) + [Snes.POWER] + noise(150)
write_movie(movie, inputs, rom, console)
with Snes(rom, console) as snes:
    snes.play(inputs)
    snes.frame(0, 120)
    with open(memory, "w") as f:
        f.write(snes.read(int(address, 0), int(size, 0)).hex() + "\n")
    rate = (len(inputs) + 120) / (snes.nanoseconds / 1e9)
    assert abs(rate - float(snes.FPS)) < 0.01 and round(rate) == {"SNES_US": 60, "SNES_EU": 50}[console], rate
