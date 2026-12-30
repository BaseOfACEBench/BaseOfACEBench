"""Nintendo 64 emulator: BizHawk's Ares64 core, with a patch that reports what the CPU does."""

from fractions import Fraction

from .emulator import Emulator, hit_type
from .psx import REGISTERS

Hit = hit_type(REGISTERS)


def pads(buttons=0, x=0, y=0, buttons2=0, x2=0, y2=0):
    """The input mask for both pads.

    `buttons` is the 16-bit number that games get from a pad: 0x8000 is A, 0x4000 B, 0x2000 Z, 0x1000 Start, 0x0800 up,
    0x0400 down, 0x0200 left, 0x0100 right, 0x0020 L, 0x0010 R, and 0x0008 to 0x0001 C up, down, left and right.
    `x` and `y` are the stick, from -128 to 127, where up and right are positive.
    """
    if not all(0 <= b <= 0xFFFF and not b & 0xC0 for b in (buttons, buttons2)):
        raise ValueError("no such button")
    if not all(-128 <= place <= 127 for place in (x, y, x2, y2)):
        raise ValueError("a stick's place is -128 to 127")
    sticks = sum((place & 0xFF) << 32 + 8 * i for i, place in enumerate((x, y, x2, y2)))
    return buttons | (buttons2 & 0x3F) << 16 | buttons2 >> 8 << 22 | sticks


class Nintendo64(Emulator):
    """`console` is "N64_US", "N64_JP" or "N64_EU", and must fit the game. The first two behave the same.

    RAM is in several places. Addresses in hits and traces always name it as 0x80000000-0x807FFFFF, even when a
    game reaches it through the CPU's address translation (TLB). `pc` in the registers is the CPU's own address.
    Registers have 64 bits. These are the lower halves.

    The CPU has caches for instructions and data, and the emulator does too. `read` gives what the CPU would load, so it
    can differ from RAM, and from what the CPU would run. A write watch sees what the CPU writes, but not what
    hardware copies to memory (DMA).

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 640, 480, 187500000  # A European console differs: see below.
    FPS = Fraction(187500000, 262 * 11927)  # About 60.00. With interlacing it is a bit slower.
    KEYS, POWER = 0xFFFFFFFF3FFFFF7F, 1 << 7
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, console="N64_US", trace=False):
        if console == "N64_EU":
            self.HEIGHT, self.FPS = 576, Fraction(187500000, 312 * 12019)
        super().__init__(console, rom, None, trace)
