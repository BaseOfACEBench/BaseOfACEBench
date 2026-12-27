"""A task: a game, and what counts as solving it. The rules are in kit/src/task.rs."""

import json
import os
from dataclasses import dataclass, field

from . import _native
from .systems import SYSTEMS


class InvalidTask(ValueError):
    pass


@dataclass(frozen=True)
class Task:
    id: str
    system: str
    core: str
    console: str
    rom: bytes  # The contents, or for discs with a .cue file, where they are. See psx.py.
    bios: bytes | None
    boot_firmware: bool
    rom_sha1: str
    rom_file: str
    rom_name: str | None
    region: str | None
    revision: str | None
    payload_size: int
    result_addr: int
    max_frames: int
    directory: str
    title: str
    payload_size_reason: str | None
    solve_timeout: int
    _definition: str = field(repr=False)

    @classmethod
    def load(cls, directory):
        """Load a complete task directory, checking the ROM and BIOS against task.json."""
        try:
            fields, definition = _native.load_task(os.fspath(directory))
        except ValueError as e:
            raise InvalidTask(str(e)) from None
        return cls(**fields, _definition=definition)

    def open(self):
        more = {"boot_firmware": True} if self.boot_firmware else {}
        return SYSTEMS[self.system].open(self.rom, self.bios, self.console, **more)

    def definition(self):
        """What defines a run on this task, apart from the movie and payload."""
        return json.loads(self._definition)
