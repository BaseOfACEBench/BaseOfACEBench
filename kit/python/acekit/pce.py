"""PC Engine, TurboGrafx-16 and SuperGrafx emulator, also with a CD drive: BizHawk's TurboNyma core (Mednafen), with a patch that reports
what the CPU does."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = ["pc", "a", "x", "y", "s", "p", "mpr0", "mpr1", "mpr2", "mpr3", "mpr4", "mpr5", "mpr6", "mpr7"]

Hit = hit_type(REGISTERS)


OPEN_TRAY, CLOSE_TRAY = 1 << 41, 1 << 42


def insert(disc):
    """The input mask that closes the disc tray with a disc in it, numbered from 0, or None for no disc.

    Open the tray first, with bit 41. Add other buttons with |.
    """
    if disc is not None and not 0 <= disc <= 127:
        raise ValueError("no such disc")
    return CLOSE_TRAY | (255 if disc is None else disc) << 48


class PcEngine(Emulator):
    """`console` is "TG16", "PCE" or "SGX". The first two behave the same. With a CD drive, "TG16_CD" or "PCE_CD":
    `rom` is then what `Task.load` or `acekit.psx.discs` gives, and `bios` the System Card.

    Addresses are the CPU's, with 16 bits. `mpr0` to `mpr7` say which 8 KiB is at $0000, $2000 and so on: $F8 is
    RAM, $FF is the hardware, and $00-$7F is the HuCard. With a CD drive, $68-$87 is more RAM. Games switch them, so an address in a hit or trace can be
    different code at different times. Look at the `mpr` registers of the hit to tell.

    A write watch sees what the CPU writes, but not what hardware copies.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 512, 464, 21477273
    FPS = Fraction(1003715493, 1 << 24)  # About 59.83.
    KEYS, POWER = 0xFF_FFFFFFFF, 1 << 40  # With a CD drive, there are also the disc tray's.
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, console="PCE", trace=False, bios=None):
        super().__init__(console, rom, bios, trace)
