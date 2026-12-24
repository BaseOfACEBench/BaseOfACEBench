"""Game Boy emulator: the SameBoy library that ships with BizHawk."""

from .emulator import Emulator, hit_type

REGISTERS = ["pc", "af", "bc", "de", "hl", "sp"]

Hit = hit_type(REGISTERS)


class GameBoy(Emulator):
    WIDTH, HEIGHT, CLOCK = 160, 144, 1 << 21
    KEYS, POWER = 0xFF, 0x100
    REGISTERS, HIT = REGISTERS, Hit

    def __init__(self, rom, console="DMG_B"):
        if console not in ("DMG_B", "CGB_E"):
            raise ValueError(f"unknown console {console}")
        super().__init__(console, rom)
