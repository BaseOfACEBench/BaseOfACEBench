"""The supported systems: emulator, payload type, and where payloads may go."""

from dataclasses import dataclass
from typing import Callable

from . import _native, payloads
from .genesis import Genesis, SegaCd
from .mgba import GameBoyAdvance
from .n64 import Nintendo64
from .nds import NintendoDS
from .nes import Nes
from .ngpc import NeoGeoPocket
from .pce import PcEngine
from .psx import PlayStation
from .saturn import Saturn
from .sms import MasterSystem
from .snes import Snes
from .sameboy import GameBoy
from .wonderswan import WonderSwan


@dataclass(frozen=True)
class System:
    consoles: tuple
    emulator: type
    open: Callable  # (rom, bios, console) -> Emulator. The DS also takes boot_firmware.
    payload: Callable  # (size, payload_addr, result_addr) -> Payload
    ram: tuple  # (start, end) ranges. A payload must fit inside one.
    align: int
    payload_size: int


_TYPES = {
    "gameboy": (GameBoy, lambda rom, bios, console: GameBoy(rom, console, bios), payloads.sm83),
    "gba": (GameBoyAdvance, lambda rom, bios, console: GameBoyAdvance(rom, bios), payloads.arm),
    "genesis": (Genesis, lambda rom, bios, console: Genesis(rom) if console == "MD1_US" else SegaCd(rom, bios, console), payloads.m68k),
    "n64": (Nintendo64, lambda rom, bios, console: Nintendo64(rom, console), payloads.vr4300),
    "nds": (NintendoDS, lambda rom, bios, console, **more: NintendoDS(rom, bios, **more), payloads.arm),
    "nes": (Nes, lambda rom, bios, console: Nes(rom), payloads.mos6502),
    "ngpc": (NeoGeoPocket, lambda rom, bios, console: NeoGeoPocket(rom), payloads.tlcs900h),
    "pce": (PcEngine, lambda rom, bios, console: PcEngine(rom, console, bios=bios), payloads.huc6280),
    "psx": (PlayStation, lambda rom, bios, console: PlayStation(rom, bios, console=console), payloads.mips),
    "saturn": (Saturn, lambda rom, bios, console: Saturn(rom, bios, console), payloads.sh2),
    "sms": (MasterSystem, lambda rom, bios, console: MasterSystem(rom, console), payloads.z80),
    "snes": (Snes, lambda rom, bios, console: Snes(rom, console), payloads.wdc65816),
    "wonderswan": (WonderSwan, lambda rom, bios, console: WonderSwan(rom, console), payloads.v30mz),
}
SYSTEMS = {name: System(tuple(consoles), *_TYPES[name], tuple(ram), align, size)
           for name, consoles, ram, align, size in _native.all_systems()}
