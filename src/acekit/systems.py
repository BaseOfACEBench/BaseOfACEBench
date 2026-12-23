"""The supported systems: emulator, payload type, and where payloads may go."""

from dataclasses import dataclass
from typing import Callable

from . import payloads
from .mgba import GameBoyAdvance
from .sameboy import GameBoy


@dataclass(frozen=True)
class System:
    consoles: tuple
    emulator: type
    open: Callable  # (rom, bios, console) -> Emulator
    payload: Callable  # (size, payload_addr, result_addr) -> Payload
    ram: tuple  # (start, end) ranges. A payload must fit inside one.
    align: int


SYSTEMS = {
    "gameboy": System(
        ("DMG_B", "CGB_E"), GameBoy, lambda rom, bios, console: GameBoy(rom, console),
        payloads.sm83, ((0x8000, 0x10000),), 1),
    "gba": System(
        ("AGB",), GameBoyAdvance, lambda rom, bios, console: GameBoyAdvance(rom, bios),
        payloads.arm, ((0x02000000, 0x02040000), (0x03000000, 0x03008000)), 4),
}
