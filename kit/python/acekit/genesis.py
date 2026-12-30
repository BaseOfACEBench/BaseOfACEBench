"""Genesis and Sega CD emulators: the Genesis Plus GX core of BizHawk. See sms.py for the Master System and Game Gear."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = [f"d{i}" for i in range(8)] + [f"a{i}" for i in range(7)] + ["sp", "pc", "sr"]

Hit = hit_type(REGISTERS)


class Genesis(Emulator):
    """Addresses are the 68000's. The sound processor, a Z80, can't be watched.

    Work RAM repeats through $E00000-$FFFFFF. Addresses in hits and traces always
    name it as $FF0000-$FFFFFF. A write watch also reports writes that start up to 3
    bytes before the address, as the core doesn't say how long a write is.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 320, 224, 53693175
    FPS = Fraction(53693175, 3420 * 262)
    KEYS, POWER = 0x1FF, 0x200
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, trace=False):
        super().__init__("MD1_US", rom, None, trace)


PREVIOUS_DISC, NEXT_DISC = 1 << 10, 1 << 11


class SegaCd(Emulator):
    """`rom` is what `Task.load` or `acekit.psx.discs` gives. `console` is "SCD_US", "SCD_JP" or "SCD_EU". It must fit the
    disc, and so must the BIOS.

    Addresses are those of the first 68000, the one that the Genesis has too. The one in the CD's hardware can't be
    watched, and neither can the Z80. RAM that is not switched in for the first one reads as $FF.

    Work RAM has its usual name, $FF0000-$FFFFFF, in hits and traces. A write watch also reports writes that start up
    to 3 bytes before the address, as the core doesn't say how long a write is.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 320, 224, 53693175
    FPS = Fraction(53693175, 3420 * 262)
    KEYS, POWER = 0xDFF, 0x200
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, bios, console="SCD_US", trace=False):
        if console == "SCD_EU":
            self.HEIGHT, self.CLOCK, self.FPS = 240, 53203424, Fraction(53203424, 3420 * 313)  # About 49.70.
        super().__init__(console, rom, bios, trace)
