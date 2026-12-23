"""Game Boy emulator (SameBoy). This is the reference machine for grading."""

import ctypes as C
import os
import struct
import zlib

DMG = 0x002
CGB = 0x205


def _lib():
    lib = C.CDLL(os.environ["ACEKIT_GBSHIM"])
    p, sz, u16 = C.c_void_p, C.c_size_t, C.c_uint16
    for name, res, args in (
        ("new", p, [C.c_char_p, sz, C.c_char_p, sz, C.c_int, C.c_uint64]),
        ("free", None, [p]),
        ("frame", None, [p, C.c_uint8]),
        ("ticks", C.c_uint64, [p]),
        ("audio_enable", None, [p, C.c_uint]),
        ("audio_drain", sz, [p, C.c_char_p]),
        ("run_until", C.c_int, [p, u16, C.c_uint8, C.c_uint64]),
        ("step", None, [p]),
        ("watch", None, [p, u16, C.c_char_p, u16]),
        ("entered", C.c_int, [p]),
        ("read", None, [p, u16, C.c_char_p, sz]),
        ("write", None, [p, u16, C.c_uint8]),
        ("regs", None, [p, C.POINTER(u16)]),
        ("trace", sz, [p, C.POINTER(u16), sz]),
        ("state_size", sz, [p]),
        ("state_save", None, [p, C.c_char_p]),
        ("state_load", C.c_int, [p, C.c_char_p, sz]),
        ("pixels", p, [p, C.POINTER(C.c_uint), C.POINTER(C.c_uint)]),
    ):
        fn = getattr(lib, "shim_" + name)
        fn.restype, fn.argtypes = res, args
    return lib


class GameBoy:
    def __init__(self, rom, model=DMG, seed=0):
        self._l = _lib()
        boot_name = "dmg_boot.bin" if model == DMG else "cgb_boot.bin"
        with open(os.path.join(os.environ["ACEKIT_GB_BOOTROMS"], boot_name), "rb") as f:
            boot = f.read()
        self._s = self._l.shim_new(rom, len(rom), boot, len(boot), model, seed)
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
        """Hold a button mask for `count` frames (see submission.BUTTONS for bits)."""
        for _ in range(count):
            self._l.shim_frame(self._s, buttons)
            self.frames += 1

    @property
    def nanoseconds(self):
        """Emulated time since power-on."""
        return self._l.shim_ticks(self._s) * 1_000_000_000 // (1 << 23)

    def play(self, inputs):
        for mask in inputs:
            self.frame(mask)

    def run_until(self, addr, buttons=0, max_steps=5_000_000):
        """Run to an execution breakpoint. Returns False if it was never reached."""
        return bool(self._l.shim_run_until(self._s, addr, buttons, max_steps))

    def step(self):
        self._l.shim_step(self._s)

    def read(self, addr, length=1):
        buf = C.create_string_buffer(length)
        self._l.shim_read(self._s, addr, buf, length)
        return buf.raw

    def write(self, addr, data):
        """Poke memory. For research only: a graded replay cannot do this."""
        for i, b in enumerate(data):
            self._l.shim_write(self._s, addr + i, b)

    def registers(self):
        out = (C.c_uint16 * 6)()
        self._l.shim_regs(self._s, out)
        return dict(zip(("af", "bc", "de", "hl", "sp", "pc"), out))

    def trace(self, count=64):
        """Addresses of the most recently executed instructions, oldest first."""
        out = (C.c_uint16 * count)()
        return list(out[: self._l.shim_trace(self._s, out, count)])

    def watch_payload(self, addr, payload):
        self._l.shim_watch(self._s, addr, payload, len(payload))

    def payload_entered(self):
        return bool(self._l.shim_entered(self._s))

    def save_state(self):
        buf = C.create_string_buffer(self._l.shim_state_size(self._s))
        self._l.shim_state_save(self._s, buf)
        return buf.raw

    def load_state(self, state):
        if self._l.shim_state_load(self._s, state, len(state)):
            raise ValueError("could not load state")

    def enable_audio(self, rate):
        self._l.shim_audio_enable(self._s, rate)

    def drain_audio(self):
        """Pending 16-bit stereo samples. Call at least once every few frames."""
        buf = C.create_string_buffer(32768)
        return buf.raw[: self._l.shim_audio_drain(self._s, buf)]

    def pixels(self):
        """The current screen as (width, height, RGBA bytes)."""
        w, h = C.c_uint(), C.c_uint()
        ptr = self._l.shim_pixels(self._s, C.byref(w), C.byref(h))
        return w.value, h.value, C.string_at(ptr, w.value * h.value * 4)

    def screenshot(self):
        """The current screen as PNG bytes."""
        width, height, raw = self.pixels()
        rows = b"".join(
            b"\0" + raw[y * width * 4 : (y + 1) * width * 4] for y in range(height)
        )

        def chunk(tag, data):
            body = tag + data
            return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

        header = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
        return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header)
                + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))
