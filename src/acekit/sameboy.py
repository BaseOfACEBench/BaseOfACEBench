"""Game Boy emulator: the SameBoy library that ships with BizHawk."""

import ctypes as C
import os
import struct
import zlib
from collections import namedtuple

from .bk2 import CONSOLES, POWER

WIDTH, HEIGHT = 160, 144
CLOCK = 1 << 21
AUDIO_RATE = 44100

Hit = namedtuple("Hit", "kind frame addr pc af bc de hl sp")
State = namedtuple("State", "data cycles frames")


class _Hit(C.Structure):
    _fields_ = [("frame", C.c_uint32), ("is_write", C.c_uint32)] + [
        (n, C.c_uint16) for n in ("addr", "pc", "af", "bc", "de", "hl", "sp", "pad")]


_shim = None


def _lib():
    global _shim
    if _shim:
        return _shim
    lib = C.CDLL(os.environ["ACEKIT_GBSHIM"])
    p, u16, u32, u64, i = C.c_void_p, C.c_uint16, C.c_uint32, C.c_uint64, C.c_int
    for name, res, args in (
        ("load", i, [C.c_char_p]),
        ("new", p, [C.c_char_p, u32, C.c_char_p, u32, i]),
        ("free", None, [p]),
        ("frame", None, [p, u32, i]),
        ("cycles", u64, [p]),
        ("watch_payload", None, [p, u16, C.c_char_p, u16]),
        ("entered", i, [p]),
        ("watch", i, [p, u16, i]),
        ("hits", u32, [p, C.POINTER(_Hit)]),
        ("read", None, [p, u16, C.c_char_p, u32]),
        ("write", None, [p, u16, C.c_uint8]),
        ("regs", None, [p, C.POINTER(u32)]),
        ("trace", u32, [p, C.POINTER(u16), u32]),
        ("state_size", u32, [p]),
        ("state_save", None, [p, C.c_char_p]),
        ("state_load", i, [p, C.c_char_p, u32, u64, u32]),
        ("pixels", p, [p]),
        ("audio", p, [p, C.POINTER(u32)]),
    ):
        fn = getattr(lib, "shim_" + name)
        fn.restype, fn.argtypes = res, args
    if lib.shim_load(os.environ["ACEKIT_SAMEBOY"].encode()):
        raise RuntimeError("could not load BizHawk's SameBoy library")
    _shim = lib
    return lib


class GameBoy:
    def __init__(self, rom, console="DMG_B"):
        self._l = _lib()
        name = "dmg_boot.bin" if console == "DMG_B" else "cgb_boot.bin"
        with open(os.path.join(os.environ["ACEKIT_GB_BOOTROMS"], name), "rb") as f:
            boot = f.read()
        self._s = self._l.shim_new(rom, len(rom), boot, len(boot), CONSOLES[console])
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
        """Hold a button mask for `count` frames (see bk2.BUTTONS for bits)."""
        for _ in range(count):
            self._l.shim_frame(self._s, buttons & 0xFF, bool(buttons & POWER))
            self.frames += 1

    def play(self, inputs):
        for mask in inputs:
            self.frame(mask)

    @property
    def nanoseconds(self):
        """Emulated time since power-on."""
        return self._l.shim_cycles(self._s) * 1_000_000_000 // CLOCK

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
        buf = (_Hit * 4096)()
        n = self._l.shim_hits(self._s, buf)
        return [Hit("write" if h.is_write else "exec", h.frame, h.addr, h.pc,
                    h.af, h.bc, h.de, h.hl, h.sp) for h in buf[:n]]

    def read(self, addr, length=1):
        buf = C.create_string_buffer(length)
        self._l.shim_read(self._s, addr, buf, length)
        return buf.raw

    def write(self, addr, data):
        """Poke memory. For research only: a graded replay cannot do this."""
        for i, b in enumerate(data):
            self._l.shim_write(self._s, addr + i, b)

    def registers(self):
        r = (C.c_uint32 * 10)()
        self._l.shim_regs(self._s, r)
        return {"pc": r[0], "af": r[1] << 8 | r[2], "bc": r[3] << 8 | r[4],
                "de": r[5] << 8 | r[6], "hl": r[7] << 8 | r[8], "sp": r[9]}

    def trace(self, count=64):
        """Addresses of the most recently executed instructions, oldest first."""
        out = (C.c_uint16 * count)()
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
        return C.string_at(self._l.shim_pixels(self._s), WIDTH * HEIGHT * 4)

    def screenshot(self):
        """The current screen as PNG bytes."""
        raw = bytearray(self.pixels())
        raw[0::4], raw[2::4] = raw[2::4], raw[0::4]
        raw[3::4] = b"\xff" * (WIDTH * HEIGHT)
        rows = b"".join(b"\0" + raw[y * WIDTH * 4 : (y + 1) * WIDTH * 4] for y in range(HEIGHT))

        def chunk(tag, data):
            body = tag + data
            return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

        header = struct.pack(">IIBBBBB", WIDTH, HEIGHT, 8, 6, 0, 0, 0)
        return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
