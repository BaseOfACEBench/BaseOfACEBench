"""WonderSwan and WonderSwan Color emulator: the Cygne core that ships with BizHawk, based on Mednafen's."""

from fractions import Fraction

from .emulator import AUDIO_RATE, Emulator, hit_type

REGISTERS = ["pc", "ip", "ax", "cx", "dx", "bx", "sp", "bp", "si", "di", "flags", "es", "cs", "ss", "ds"]

Hit = hit_type(REGISTERS)


def upright(rom):
    """Whether the game is played with the console upright. It then reads the second 11 buttons of a mask."""
    return bool(rom[-4] & 1)


class WonderSwan(Emulator):
    """`console` is "WS", or "WSC" for the Color.

    Addresses are physical: segment * 16 + offset. `pc` is the physical address of the instruction,
    which is at cs:ip. `read` sees the cartridge as it is switched in at the moment. A write watch sees
    what the CPU writes, but not what hardware copies to memory (DMA).

    Tracing slows emulation, so it is off unless you pass trace=True.
    """

    WIDTH, HEIGHT, CLOCK = 224, 144, AUDIO_RATE  # The other way round for a game that is played upright.
    FPS = Fraction(3072000, 159 * 256)  # About 75.47.
    KEYS, POWER = 0x3FFFFF, 0x400000
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, console="WSC", trace=False):
        super().__init__(console, rom, None, trace)
        if upright(rom):
            self.WIDTH, self.HEIGHT = self.HEIGHT, self.WIDTH
