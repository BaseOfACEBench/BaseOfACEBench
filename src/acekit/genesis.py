"""Genesis emulator: the Genesis Plus GX core that ships with BizHawk. See sms.py for the Master System and Game Gear."""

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
