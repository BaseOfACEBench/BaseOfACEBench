"""PC Engine, TurboGrafx-16 and SuperGrafx emulator: BizHawk's TurboNyma core (Mednafen), with a patch that reports
what the CPU does."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = ["pc", "a", "x", "y", "s", "p", "mpr0", "mpr1", "mpr2", "mpr3", "mpr4", "mpr5", "mpr6", "mpr7"]

Hit = hit_type(REGISTERS)


class PcEngine(Emulator):
    """`console` is "TG16", "PCE" or "SGX". The first two behave the same.

    Addresses are the CPU's, with 16 bits. `mpr0` to `mpr7` say which 8 KiB is at $0000, $2000 and so on: $F8 is
    RAM, $FF is the hardware, and $00-$7F is the HuCard. Games switch them, so an address in a hit or trace can be
    different code at different times. Look at the `mpr` registers of the hit to tell.

    A write watch sees what the CPU writes, but not what hardware copies.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 512, 464, 21477273
    FPS = Fraction(1003715493, 1 << 24)  # About 59.83.
    KEYS, POWER = 0xFF_FFFFFFFF, 1 << 40
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, console="PCE", trace=False):
        super().__init__(console, rom, None, trace)
