"""Game Boy emulator: the SameBoy library that ships with BizHawk."""

import ctypes as C
import os
from collections import namedtuple

from .emulator import Emulator

MODELS = {"DMG_B": 0x002, "CGB_E": 0x205}

Hit = namedtuple("Hit", "kind frame addr pc af bc de hl sp")


class _Hit(C.Structure):
    _fields_ = [("frame", C.c_uint32), ("is_write", C.c_uint32)] + [
        (n, C.c_uint16) for n in ("addr", "pc", "af", "bc", "de", "hl", "sp", "pad")]


class GameBoy(Emulator):
    WIDTH, HEIGHT, CLOCK = 160, 144, 1 << 21
    KEYS, POWER = 0xFF, 0x100
    SHIM, CORE, HIT = "ACEKIT_GBSHIM", "ACEKIT_SAMEBOY", _Hit

    def __init__(self, rom, console="DMG_B"):
        name = "dmg_boot.bin" if console == "DMG_B" else "cgb_boot.bin"
        with open(os.path.join(os.environ["ACEKIT_GB_BOOTROMS"], name), "rb") as f:
            super().__init__(rom, f.read(), MODELS[console])

    @staticmethod
    def _hit(h):
        return Hit("write" if h.is_write else "exec", h.frame, h.addr, h.pc,
                   h.af, h.bc, h.de, h.hl, h.sp)

    def registers(self):
        r = self._registers(10)
        return {"pc": r[0], "af": r[1] << 8 | r[2], "bc": r[3] << 8 | r[4],
                "de": r[5] << 8 | r[6], "hl": r[7] << 8 | r[8], "sp": r[9]}
