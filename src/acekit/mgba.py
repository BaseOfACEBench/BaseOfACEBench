"""Game Boy Advance emulator: the mGBA library that ships with BizHawk."""

import ctypes as C
from collections import namedtuple

from .emulator import Emulator

REGISTERS = [f"r{i}" for i in range(13)] + ["sp", "lr", "pc", "cpsr"]

Hit = namedtuple("Hit", ["kind", "frame", "addr", *REGISTERS])


class _Hit(C.Structure):
    _fields_ = [("frame", C.c_uint32), ("is_write", C.c_uint32), ("addr", C.c_uint32),
                ("regs", C.c_uint32 * 17)]


class GameBoyAdvance(Emulator):
    """`pc` is as the CPU sees it: past the current instruction.

    Tracing slows emulation, so it is off unless you pass trace=True.
    Execution watches slow it down just as much.
    """

    WIDTH, HEIGHT, CLOCK = 240, 160, 1 << 24
    KEYS, POWER = 0x3FF, 0x400
    SHIM, CORE, HIT = "ACEKIT_GBASHIM", "ACEKIT_MGBA", _Hit

    def __init__(self, rom, bios, trace=False):
        super().__init__(rom, bios)
        if trace:
            self._l.shim_set_tracing(C.c_void_p(self._s), 1)

    @staticmethod
    def _hit(h):
        return Hit("write" if h.is_write else "exec", h.frame, h.addr, *h.regs)

    def registers(self):
        return dict(zip(REGISTERS, self._registers(18)))
