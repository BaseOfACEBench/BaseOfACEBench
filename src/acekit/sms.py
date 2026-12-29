"""Master System and Game Gear emulator: the Genesis Plus GX core of BizHawk, built to report what the Z80 does."""

from fractions import Fraction

from .emulator import Emulator, hit_type

REGISTERS = ["pc", "sp", "af", "bc", "de", "hl", "ix", "iy", "af2", "bc2", "de2", "hl2"]

Hit = hit_type(REGISTERS)


class MasterSystem(Emulator):
    """`console` is "SMS_US", "SMS_JP" or "SMS_EU", or for the Game Gear "GG_US" or "GG_JP".

    Work RAM is 8 KiB from $C000, and again from $E000. Addresses in hits and traces always name it as
    $C000-$DFFF. `read` sees the cartridge as it is switched in at the moment.

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 256, 224, 53693175
    FPS = Fraction(53693175, 3420 * 262)  # About 59.92.
    KEYS, POWER = 0x1FFF, 0x2000
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, console="SMS_US", trace=False):
        super().__init__(console, rom, None, trace)
        if console.startswith("GG"):
            # Master System games on a Game Gear cartridge have a wider picture, which the console shrinks.
            wide = len(self.pixels()) > 160 * 144 * 4
            self.WIDTH, self.HEIGHT = (256, 192) if wide else (160, 144)
            self.KEYS, self.POWER = 0x7F, 0x80
        elif console == "SMS_EU":
            self.CLOCK = 53203424
            self.FPS = Fraction(53203424, 3420 * 313)  # About 49.70.
