"""What every emulated console here can do. See sameboy.py, mgba.py and genesis.py.

The work is done in Rust: see kit/src/emulator. This gives it a Python interface.
"""

import os
import weakref
from collections import namedtuple
from fractions import Fraction

from . import _native

AUDIO_RATE = _native.AUDIO_RATE

State = namedtuple("State", "data cycles frames")


class Emulator:
    # Set by each console:
    WIDTH = HEIGHT = CLOCK = 0
    FPS = Fraction(4194304, 70224)  # About 59.73. Game Boy and Game Boy Advance share it.
    KEYS = POWER = 0  # Which bits of an input mask are buttons, and which is Power.
    REGISTERS = ()
    HIT = None  # The type of a watch hit.

    def __init__(self, console, rom, bios=None, trace=False, boot_firmware=False):
        self._console = _native.Console(console, bytes(rom), bios and bytes(bios), boot_firmware)
        self.frames = 0
        _open.add(self)
        if trace:
            self._console.set_tracing(True)

    def close(self):
        self._console.close()
        _open.discard(self)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        self.close()

    def frame(self, buttons=0, count=1):
        """Hold a button mask for `count` frames (bits are listed in bk2.py)."""
        self._console.frame(buttons, count)
        self.frames += count

    def play(self, inputs):
        inputs = list(inputs)
        self._console.play(inputs)
        self.frames += len(inputs)

    @property
    def nanoseconds(self):
        """Emulated time since power-on."""
        return self._console.nanoseconds()

    def watch_exec(self, addr):
        """Record a hit whenever the instruction at `addr` is about to execute."""
        self._console.watch(addr, False)

    def watch_write(self, addr):
        """Record a hit whenever the CPU writes to `addr`."""
        self._console.watch(addr, True)

    def hits(self):
        """Watch hits since the last call, oldest first (at most 4096)."""
        return [self.HIT("write" if write else "exec", frame, addr, *registers[:len(self.HIT._fields) - 3])
                for write, frame, addr, registers in self._console.hits()]

    def read(self, addr, length=1):
        return self._console.read(addr, length)

    def write(self, addr, data):
        """Poke memory. For research only: a graded replay cannot do this."""
        self._console.write(addr, bytes(data))

    def registers(self):
        return dict(zip(self.REGISTERS, self._console.registers()))

    def trace(self, count=64):
        """Addresses of the most recently executed instructions, oldest first."""
        return self._console.trace(count)

    def watch_payload(self, addr, payload):
        self._console.watch_payload(addr, bytes(payload))

    def payload_entered(self):
        return self._console.payload_entered()

    def save_state(self):
        return State(self._console.save_state(), self._console.cycles(), self.frames)

    def load_state(self, state):
        self._console.load_state(bytes(state.data), state.cycles, state.frames)
        self.frames = state.frames

    def audio(self):
        """The last frame's sound: 16-bit stereo samples at AUDIO_RATE."""
        return self._console.audio()

    def pixels(self):
        """The current screen as WIDTH x HEIGHT pixels of B, G, R and one unused byte."""
        return self._console.pixels()

    def screenshot(self):
        """The current screen as PNG bytes."""
        return self._console.screenshot()


def hit_type(registers):
    return namedtuple("Hit", ["kind", "frame", "addr", *registers])


# The Genesis core keeps the console in memory that a fork shares instead of copying.
# So save it before every fork, and rebuild it in the child.
_open = weakref.WeakSet()


def _before_fork():
    for emulator in _open:
        emulator._console.before_fork()


def _in_child():
    for emulator in _open:
        try:
            emulator._console.in_child()
        except ValueError:
            os._exit(1)  # Python ignores exceptions here, and going on would change the parent's console.


os.register_at_fork(before=_before_fork, after_in_child=_in_child)
