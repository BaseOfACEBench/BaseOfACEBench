"""SNES emulator: BizHawk's bsnes v115+ core, which also emulates cartridge processors."""

from fractions import Fraction

from .emulator import Emulator, hit_type

_CPU = ["pc", "a", "x", "y", "s", "d", "db", "p", "e"]
REGISTERS = _CPU + [f"sa1_{name}" for name in _CPU] + ["on_sa1"]
SA1 = 1 << 24

Hit = hit_type(REGISTERS)


class Snes(Emulator):
    """Watches and traces cover both processors of a cartridge with an SA-1.

    Each byte of RAM has one name, whichever processor uses it and through whichever address:
    work RAM is $7E0000-$7FFFFF, the SA-1's internal RAM $003000-$0037FF, and cartridge RAM
    $400000 and up. ROM keeps the address that was used.

    A hit has the registers of both processors. `on_sa1` is 1 if the SA-1 caused it. In
    `trace()`, addresses that the SA-1 executed have bit 24 set (`SA1`). For write hits, `pc`
    can already be past the instruction.
    """

    WIDTH, HEIGHT, CLOCK = 256, 224, 21477272
    FPS = Fraction(21477272, 357366)
    KEYS, POWER = 0xFFFFFF, 1 << 25
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, trace=False):
        super().__init__("SNES_US", rom, None, trace)
