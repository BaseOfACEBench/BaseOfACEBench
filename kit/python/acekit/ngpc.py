"""Neo Geo Pocket Color emulator: BizHawk's NeoPop core (Mednafen), with a patch that reports what the CPU does."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = ["pc", "sr", "xwa", "xbc", "xde", "xhl", "xix", "xiy", "xiz", "xsp"]

Hit = hit_type(REGISTERS)


class NeoGeoPocket(Emulator):
    """Addresses have 24 bits. The sound processor, a Z80, can't be watched.

    `xwa`, `xbc`, `xde` and `xhl` are those of the register bank in use. A write watch also sees writes by the
    built-in BIOS and by hardware (DMA).

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 160, 152, 6144000
    FPS = Fraction(1010877857, 1 << 24)  # About 60.25.
    KEYS, POWER = 0x7F, 0x80
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, trace=False):
        super().__init__("NGPC", rom, None, trace)
