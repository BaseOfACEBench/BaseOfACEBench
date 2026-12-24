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
    rom: bytes
    bios: bytes | None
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
        return SYSTEMS[self.system].open(self.rom, self.bios, self.console)

    def definition(self):
        """What defines a run on this task, apart from the movie and payload."""
        return json.loads(self._definition)
