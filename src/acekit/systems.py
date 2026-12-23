"""The supported systems: emulator, payload type, and where payloads may go."""

from dataclasses import dataclass
from typing import Callable

from . import payloads
from .genesis import Genesis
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
    payload_size: int  # The same for every game, so that solves compare. A task can only lower it.


SYSTEMS = {
    "gameboy": System(
        ("DMG_B", "CGB_E"), GameBoy, lambda rom, bios, console: GameBoy(rom, console),
        payloads.sm83, ((0x8000, 0x10000),), 1, 64),
    "gba": System(
        ("AGB",), GameBoyAdvance, lambda rom, bios, console: GameBoyAdvance(rom, bios),
        payloads.arm, ((0x02000000, 0x02040000), (0x03000000, 0x03008000)), 4, 256),
    "genesis": System(
        ("MD1_US",), Genesis, lambda rom, bios, console: Genesis(rom),
        payloads.m68k, ((0xFF0000, 0x1000000),), 2, 256),
}
