"""Game Boy Advance emulator: the mGBA library that ships with BizHawk."""

from .emulator import Emulator, hit_type

REGISTERS = [f"r{i}" for i in range(13)] + ["sp", "lr", "pc", "cpsr"]

Hit = hit_type(REGISTERS)


class GameBoyAdvance(Emulator):
    """`pc` is as the CPU sees it: past the current instruction.

    Tracing slows emulation, so it is off unless you pass trace=True.
    Execution watches slow it down just as much.
    """

    WIDTH, HEIGHT, CLOCK = 240, 160, 1 << 24
    KEYS, POWER = 0x3FF, 0x400
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, bios, trace=False):
        super().__init__("AGB", rom, bios, trace)
