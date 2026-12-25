"""NES emulator: the QuickerNES core that ships with BizHawk, as "QuickNes"."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = ["pc", "a", "x", "y", "sp", "p"]

Hit = hit_type(REGISTERS)


class Nes(Emulator):
    """Hits and traces name work RAM as $0000-$07FF, whichever of its four copies the CPU used.

    In hits, `p` lacks the N, Z and C flags, which the core keeps elsewhere while it runs.
    `read` sees work RAM and the cartridge. Elsewhere, such as at $2000-$5FFF, it returns $F2,
    as does running code there. A real NES would read the hardware registers.
    """

    WIDTH, HEIGHT, CLOCK = 256, 224, 39375000
    FPS = Fraction(39375000, 655171)
    KEYS, POWER = 0xFFFF, 0x20000
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, trace=False):
        super().__init__("NES_US", rom, None, trace)
