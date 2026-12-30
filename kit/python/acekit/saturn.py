"""Saturn emulator: BizHawk's Saturnus core (Mednafen), with a patch that reports what the two main processors do."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = [f"r{i}" for i in range(16)] + ["pc", "pr", "sr", "gbr", "vbr", "mach", "macl", "cpu"]

Hit = hit_type(REGISTERS)
OPEN_TRAY, CLOSE_TRAY = 1 << 27, 1 << 28


def insert(disc):
    """The input mask that closes the disc tray with a disc in it, numbered from 0, or None for no disc.

    Open the tray first, with bit 27. Add other buttons with |.
    """
    if disc is not None and not 0 <= disc <= 127:
        raise ValueError("no such disc")
    return CLOSE_TRAY | (255 if disc is None else disc) << 32


class Saturn(Emulator):
    """`rom` is what `Task.load` or `acekit.psx.discs` gives. `console` is "SAT_US", "SAT_JP" or "SAT_EU". It must fit
    the disc, and so must the BIOS.

    There are two main processors, both SH-2. `cpu` in a hit says which it was: 0 or 1. In a trace, addresses of the
    second have their lowest bit set. `registers()` is about the first, and its `pc` is where it fetches instructions,
    which is a little after the one that it runs. The sound processor and the DSPs can't be watched.

    Fast RAM is $06000000-$060FFFFF, and slow RAM $00200000-$002FFFFF. Hits and traces name them so, whether they are
    used through the caches or not. A write watch sees what these processors write, but not what hardware copies.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 704, 480, 1746818182
    FPS = Fraction(1004670503, 1 << 24)  # About 59.88, as interlaced.
    KEYS, POWER = 0xFF_1BFFFFFF, 1 << 26
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, bios, console="SAT_US", trace=False):
        if console == "SAT_EU":
            self.HEIGHT, self.CLOCK, self.FPS = 512, 1734687500, Fraction(838190247, 1 << 24)  # About 49.96.
        super().__init__(console, rom, bios, trace)
