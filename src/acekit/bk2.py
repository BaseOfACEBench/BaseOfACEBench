"""BizHawk movies (.bk2). The rules are in kit/src/bk2.rs."""

import json
from dataclasses import dataclass

from . import _native

# Subtitles with these messages tell the renderer what is happening.
ACE_START, PAYLOAD_ENTRY = _native.ACE_START, _native.PAYLOAD_ENTRY


@dataclass(frozen=True)
class Console:
    """How BizHawk describes one machine in a movie."""

    platform: str
    core: str
    # Bit n of an input mask is buttons[n]. The last one is Power, which
    # power-cycles the console on that frame.
    buttons: tuple
    player: str  # What BizHawk puts before the names of the pad's buttons.
    needs_bios: bool
    sync: dict  # The settings that define the machine.

    def mask(self, *names):
        """The input mask for some buttons, such as mask("a", "start")."""
        return sum(1 << self.buttons.index(n) for n in set(names))


CONSOLES = {name: Console(platform, core, tuple(buttons), player, needs_bios, json.loads(sync))
            for name, platform, core, buttons, player, needs_bios, sync in _native.consoles()}


class InvalidMovie(ValueError):
    pass


def write_movie(path, inputs, rom, console="DMG_B", bios=None, subtitles=(), boot_firmware=False):
    """Write a movie that starts from power-on, with one input mask per frame.

    `path` can also be a file object. `rom` and `bios` are the file contents
    (for the DS, `bios` is its three files, one after the other). Only
    their hashes go into the movie. `subtitles` are (first frame, frames, message).
    `boot_firmware` must be as in task.json.
    """
    data = _native.write_movie(list(inputs), bytes(rom), console, bios and bytes(bios),
                               [tuple(s) for s in subtitles], boot_firmware)
    if hasattr(path, "write"):
        path.write(data)
    else:
        with open(path, "wb") as f:
            f.write(data)


def read_subtitles(data):
    """The movie's [(first frame, frames, message)], in order.

    They never affect the game or the verdict, so unusable ones are skipped.
    """
    return _native.read_subtitles(bytes(data))


def read_movie(data, rom, console, max_frames, bios=None, boot_firmware=False):
    """Check a movie against a task's machine and return its input masks."""
    try:
        return _native.read_movie(bytes(data), bytes(rom), console, max_frames, bios and bytes(bios), boot_firmware)
    except ValueError as e:
        raise InvalidMovie(str(e)) from None
