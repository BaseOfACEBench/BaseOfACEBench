"""Genesis emulator: the Genesis Plus GX core that ships with BizHawk."""

import ctypes as C
import os
import weakref
from collections import namedtuple
from fractions import Fraction

from .emulator import Emulator

REGISTERS = [f"d{i}" for i in range(8)] + [f"a{i}" for i in range(7)] + ["sp", "pc", "sr"]

Hit = namedtuple("Hit", ["kind", "frame", "addr", *REGISTERS])


class _Hit(C.Structure):
    _fields_ = [("frame", C.c_uint32), ("is_write", C.c_uint32), ("addr", C.c_uint32),
                ("regs", C.c_uint32 * len(REGISTERS))]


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
    SHIM, CORE, HIT = "ACEKIT_GENSHIM", "ACEKIT_GPGX", _Hit

    def __init__(self, rom, trace=False):
        super().__init__(rom, b"")
        _open.add(self)
        if trace:
            self._l.shim_set_tracing(C.c_void_p(self._s), 1)

    @staticmethod
    def _hit(h):
        return Hit("write" if h.is_write else "exec", h.frame, h.addr, *h.regs)

    def registers(self):
        return dict(zip(REGISTERS, self._registers(len(REGISTERS))))


# This core keeps the console in memory that a fork shares instead of copying. So
# save it before every fork, and rebuild it in the child.
_open = weakref.WeakSet()


def _before_fork():
    for gen in _open:
        if gen._s and not gen._l.shim_state_size(gen._s):
            raise RuntimeError("could not save the console before a fork")


def _in_child():
    for gen in _open:
        if gen._s and gen._l.shim_restart(C.c_void_p(gen._s)):
            os._exit(1)  # Python ignores exceptions here, and going on would change the parent's console.


os.register_at_fork(before=_before_fork, after_in_child=_in_child)
