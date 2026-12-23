"""Minimal headless libretro host, used to cross-check on an independent emulator.

One host serves every console that has a libretro core. Cores keep global state,
so run one instance per process.
"""

import ctypes as C
import tempfile

# libretro joypad ids, in submission.BUTTONS order.
_IDS = {7: 0, 6: 1, 4: 2, 5: 3, 8: 4, 0: 5, 2: 6, 3: 7}
_SYSTEM_RAM = 2

_ENV = C.CFUNCTYPE(C.c_bool, C.c_uint, C.c_void_p)
_VIDEO = C.CFUNCTYPE(None, C.c_void_p, C.c_uint, C.c_uint, C.c_size_t)
_AUDIO = C.CFUNCTYPE(None, C.c_int16, C.c_int16)
_BATCH = C.CFUNCTYPE(C.c_size_t, C.c_void_p, C.c_size_t)
_POLL = C.CFUNCTYPE(None)
_STATE = C.CFUNCTYPE(C.c_int16, C.c_uint, C.c_uint, C.c_uint, C.c_uint)


class _GameInfo(C.Structure):
    _fields_ = [("path", C.c_char_p), ("data", C.c_char_p),
                ("size", C.c_size_t), ("meta", C.c_char_p)]


class _Variable(C.Structure):
    _fields_ = [("key", C.c_char_p), ("value", C.c_char_p)]


class LibretroCore:
    def __init__(self, core_path, rom, options):
        self._options = {k.encode(): v.encode() for k, v in options.items()}
        self._keys = 0
        self._dir = tempfile.TemporaryDirectory()
        self._dir_name = self._dir.name.encode()
        self._rom = rom
        # Keep references: the core holds raw pointers to these.
        self._callbacks = (
            _ENV(self._environment), _VIDEO(lambda *_: None), _AUDIO(lambda *_: None),
            _BATCH(lambda _, n: n), _POLL(lambda: None), _STATE(self._input),
        )
        core = self._core = C.CDLL(core_path)
        core.retro_load_game.restype = C.c_bool
        core.retro_get_memory_data.restype = C.c_void_p
        core.retro_get_memory_size.restype = C.c_size_t
        for name, cb in zip(("environment", "video_refresh", "audio_sample",
                             "audio_sample_batch", "input_poll", "input_state"),
                            self._callbacks):
            getattr(core, "retro_set_" + name)(cb)
        core.retro_init()
        info = _GameInfo(b"game.gb", rom, len(rom), None)
        if not core.retro_load_game(C.byref(info)):
            raise RuntimeError("core rejected the ROM")

    def _environment(self, cmd, data):
        if cmd in (9, 31):  # GET_SYSTEM_DIRECTORY, GET_SAVE_DIRECTORY
            C.cast(data, C.POINTER(C.c_char_p))[0] = self._dir_name
            return True
        if cmd == 3:  # GET_CAN_DUPE
            C.cast(data, C.POINTER(C.c_bool))[0] = True
            return True
        if cmd == 10:  # SET_PIXEL_FORMAT
            return True
        if cmd == 15:  # GET_VARIABLE
            var = C.cast(data, C.POINTER(_Variable))[0]
            if var.key in self._options:
                C.cast(data, C.POINTER(_Variable))[0].value = self._options[var.key]
                return True
        return False

    def _input(self, port, device, index, button):
        if port == 0 and device == 1 and button in _IDS:
            return self._keys >> _IDS[button] & 1
        return 0

    def frame(self, buttons=0, count=1):
        self._keys = buttons
        for _ in range(count):
            self._core.retro_run()

    def play(self, inputs):
        for mask in inputs:
            self.frame(mask)

    def system_ram(self):
        size = self._core.retro_get_memory_size(_SYSTEM_RAM)
        return C.string_at(self._core.retro_get_memory_data(_SYSTEM_RAM), size)
