"""PlayStation emulator: BizHawk's Nymashock core (Mednafen), with a patch that reports what the CPU does."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = ["at", "v0", "v1", "a0", "a1", "a2", "a3", "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7",
             "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "t8", "t9", "k0", "k1", "gp", "sp", "fp", "ra",
             "pc", "hi", "lo"]

Hit = hit_type(REGISTERS)


def sticks(left_x=128, left_y=128, right_x=128, right_y=128):
    """The input mask for the analog sticks, each 0-255 from left to right or top to bottom. Add buttons with |.

    The game only sees the sticks in analog mode, which the pad's Analog button turns on and off.
    """
    places = right_x, right_y, left_x, left_y
    if not all(0 <= place <= 255 for place in places):
        raise ValueError("a stick's place is 0 to 255")
    return sum((place ^ 128) << 32 + 8 * i for i, place in enumerate(places))


class PlayStation(Emulator):
    """`rom` is the .bin file of a disc with one data track, with 2352 bytes per sector.

    Main RAM repeats in several places. Addresses in hits and traces always name it as
    0x80000000-0x801FFFFF. A write watch sees what the CPU writes, but not what hardware
    copies to memory (DMA), such as data from the disc.

    The CPU has an instruction cache that doesn't notice when memory changes, so it can
    run old code. The emulator does this too.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 700, 480, 33868800
    FPS = Fraction(125703417, 1 << 21)  # As interlaced. Without interlacing it is a bit slower.
    KEYS, POWER = 0xFFFFFFFF0003FFFF, 1 << 18
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, bios, trace=False):
        super().__init__("PSX_US", rom, bios, trace)
