"""Make a movie of random input, and write all of work RAM as it is 120 frames after its end.

sms_regions.py <rom> <console> <movie.bk2> <memory.txt>
"""

import random
import sys

from acekit.bk2 import write_movie
from acekit.sms import MasterSystem

path, console, movie, memory = sys.argv[1:]
with open(path, "rb") as f:
    rom = f.read()
rng = random.Random(0xACE)
with MasterSystem(rom, console) as sms:
    def noise(count):
        return [rng.randrange(sms.KEYS + 1) for _ in range(count)]

    inputs = [0] * 60 + noise(300) + [sms.POWER] + noise(200)
    write_movie(movie, inputs, rom, console)
    sms.play(inputs)
    sms.frame(0, 120)
    with open(memory, "w") as f:
        f.write(sms.read(0xC000, 0x2000).hex() + "\n")
