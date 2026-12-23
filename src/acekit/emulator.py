"""What every emulated console here can do. See sameboy.py, mgba.py and genesis.py."""

import ctypes as C
import os
import struct
import zlib
from collections import namedtuple
from fractions import Fraction

AUDIO_RATE = 44100

State = namedtuple("State", "data cycles frames")

_loaded = {}


def _lib(shim_path, core_path, hit_type):
    if shim_path in _loaded:
        return _loaded[shim_path]
    lib = C.CDLL(shim_path)
    p, u32, u64, i = C.c_void_p, C.c_uint32, C.c_uint64, C.c_int
    for name, res, args in (
        ("load", i, [C.c_char_p]),
        ("new", p, [C.c_char_p, u32, C.c_char_p, u32, i]),
        ("free", None, [p]),
        ("frame", None, [p, u32, i]),
        ("cycles", u64, [p]),
        ("watch_payload", None, [p, u32, C.c_char_p, u32]),
        ("entered", i, [p]),
        ("watch", i, [p, u32, i]),
        ("hits", u32, [p, C.POINTER(hit_type)]),
        ("read", None, [p, u32, C.c_char_p, u32]),
        ("write", None, [p, u32, C.c_uint8]),
        ("regs", None, [p, C.POINTER(u32)]),
        ("trace", u32, [p, C.POINTER(u32), u32]),
        ("state_size", u32, [p]),
        ("state_save", None, [p, C.c_char_p]),
        ("state_load", i, [p, C.c_char_p, u32, u64, u32]),
        ("pixels", p, [p]),
        ("audio", p, [p, C.POINTER(u32)]),
    ):
        fn = getattr(lib, "shim_" + name)
        fn.restype, fn.argtypes = res, args
    if lib.shim_load(core_path.encode()):
        raise RuntimeError(f"could not load {core_path}")
    _loaded[shim_path] = lib
    return lib


class Emulator:
    # Set by each console:
    WIDTH = HEIGHT = CLOCK = 0
    FPS = Fraction(4194304, 70224)  # About 59.73. Game Boy and Game Boy Advance share it.
    KEYS = POWER = 0  # Which bits of an input mask are buttons, and which is Power.
    SHIM = CORE = ""  # Environment variables with library paths.
    HIT = None  # The C layout of a watch hit.

    def __init__(self, rom, bios, model=0):
        self._l = _lib(os.environ[self.SHIM], os.environ[self.CORE], self.HIT)
        self._s = self._l.shim_new(rom, len(rom), bios, len(bios), model)
        if not self._s:
            raise ValueError("the emulator rejected this ROM or BIOS")
        self.frames = 0

    def close(self):
        if self._s:
            self._l.shim_free(self._s)
            self._s = None

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def frame(self, buttons=0, count=1):
        """Hold a button mask for `count` frames (bits are listed in bk2.py)."""
        for _ in range(count):
            self._l.shim_frame(self._s, buttons & self.KEYS, bool(buttons & self.POWER))
            self.frames += 1

    def play(self, inputs):
        for mask in inputs:
            self.frame(mask)

    @property
    def nanoseconds(self):
        """Emulated time since power-on."""
        return self._l.shim_cycles(self._s) * 1_000_000_000 // self.CLOCK

    def watch_exec(self, addr):
        """Record a hit whenever the instruction at `addr` is about to execute."""
        self._watch(addr, False)

    def watch_write(self, addr):
        """Record a hit whenever the CPU writes to `addr`."""
        self._watch(addr, True)

    def _watch(self, addr, is_write):
        if self._l.shim_watch(self._s, addr, is_write):
            raise ValueError("too many watches")

    def hits(self):
        """Watch hits since the last call, oldest first (at most 4096)."""
        buf = (self.HIT * 4096)()
        n = self._l.shim_hits(self._s, buf)
        return [self._hit(h) for h in buf[:n]]

    def read(self, addr, length=1):
        buf = C.create_string_buffer(length)
        self._l.shim_read(self._s, addr, buf, length)
        return buf.raw

    def write(self, addr, data):
        """Poke memory. For research only: a graded replay cannot do this."""
        for i, b in enumerate(data):
            self._l.shim_write(self._s, addr + i, b)

    def _registers(self, count):
        r = (C.c_uint32 * count)()
        self._l.shim_regs(self._s, r)
        return list(r)

    def trace(self, count=64):
        """Addresses of the most recently executed instructions, oldest first."""
        out = (C.c_uint32 * count)()
        return list(out[: self._l.shim_trace(self._s, out, count)])

    def watch_payload(self, addr, payload):
        self._l.shim_watch_payload(self._s, addr, payload, len(payload))

    def payload_entered(self):
        return bool(self._l.shim_entered(self._s))

    def save_state(self):
        buf = C.create_string_buffer(self._l.shim_state_size(self._s))
        self._l.shim_state_save(self._s, buf)
        return State(buf.raw, self._l.shim_cycles(self._s), self.frames)

    def load_state(self, state):
        if self._l.shim_state_load(self._s, state.data, len(state.data),
                                   state.cycles, state.frames):
            raise ValueError("could not load state")
        self.frames = state.frames

    def audio(self):
        """The last frame's sound: 16-bit stereo samples at AUDIO_RATE."""
        n = C.c_uint32()
        ptr = self._l.shim_audio(self._s, C.byref(n))
        return C.string_at(ptr, n.value * 4)

    def pixels(self):
        """The current screen as WIDTH x HEIGHT pixels of B, G, R and one unused byte."""
        return C.string_at(self._l.shim_pixels(self._s), self.WIDTH * self.HEIGHT * 4)

    def screenshot(self):
        """The current screen as PNG bytes."""
        w, h = self.WIDTH, self.HEIGHT
        raw = bytearray(self.pixels())
        raw[0::4], raw[2::4] = raw[2::4], raw[0::4]
        raw[3::4] = b"\xff" * (w * h)
        rows = b"".join(b"\0" + raw[y * w * 4 : (y + 1) * w * 4] for y in range(h))

        def chunk(tag, data):
            body = tag + data
            return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

        header = struct.pack(">IIBBBBB", w, h, 8, 6, 0, 0, 0)
        return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
