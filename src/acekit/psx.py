"""PlayStation emulator: BizHawk's Nymashock core (Mednafen), with a patch that reports what the CPU does."""

import os
from fractions import Fraction

from . import _native
from .emulator import Emulator, hit_type

REGISTERS = ["at", "v0", "v1", "a0", "a1", "a2", "a3", "t0", "t1", "t2", "t3", "t4", "t5", "t6", "t7",
             "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "t8", "t9", "k0", "k1", "gp", "sp", "fp", "ra",
             "pc", "hi", "lo"]

Hit = hit_type(REGISTERS)
OPEN_TRAY, CLOSE_TRAY = 1 << 19, 1 << 20


def sticks(left_x=128, left_y=128, right_x=128, right_y=128):
    """The input mask for the analog sticks, each 0-255 from left to right or top to bottom. Add buttons with |.

    The game only sees the sticks in analog mode, which the pad's Analog button turns on and off.
    """
    places = right_x, right_y, left_x, left_y
    if not all(0 <= place <= 255 for place in places):
        raise ValueError("a stick's place is 0 to 255")
    return sum((place ^ 128) << 32 + 8 * i for i, place in enumerate(places))


def insert(disc):
    """The input mask that closes the disc tray with a disc in it, numbered from 0, or None for no disc.

    Open the tray first, with bit 19. Add other buttons with |.
    """
    if disc is not None and not 0 <= disc <= 127:
        raise ValueError("no such disc")
    return CLOSE_TRAY | (255 if disc is None else disc) << 24


def discs(*cues):
    """A game made of these .cue files, one per disc, for use as `rom` everywhere. This only holds their paths."""
    return _native.discs([os.fspath(cue) for cue in cues])


class PlayStation(Emulator):
    """`rom` is the contents of the .bin file of a disc with one data track, or what `discs` or `Task.load` gives.

    `console` is "PSX_US", "PSX_JP" or "PSX_EU". It must fit the disc, and so must the BIOS.

    Main RAM repeats in several places. Addresses in hits and traces always name it as
    0x80000000-0x801FFFFF. A write watch sees what the CPU writes, but not what hardware
    copies to memory (DMA), such as data from the disc.

    The CPU has an instruction cache that doesn't notice when memory changes, so it can
    run old code. The emulator does this too.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 700, 480, 33868800  # A European console differs: see below.
    FPS = Fraction(125703417, 1 << 21)  # As interlaced. Without interlacing it is a bit slower.
    KEYS, POWER = 0xFFFFFFFFFF1BFFFF, 1 << 18
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, bios, trace=False, console="PSX_US"):
        if console == "PSX_EU":
            self.WIDTH, self.HEIGHT, self.FPS = 768, 576, Fraction(419432765, 1 << 23)
        super().__init__(console, rom, bios, trace)
