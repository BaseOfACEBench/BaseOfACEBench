"""A task, and the definition of a run: everything that decides what a movie does."""

import hashlib
import json
import os
import shutil
from dataclasses import dataclass

from .bk2 import CONSOLES
from .systems import SYSTEMS

BIZHAWK_VERSION = "2.11.1"  # Must match nix/bizhawk.nix.


def sha1(data):
    return hashlib.sha1(data).hexdigest()


class InvalidTask(ValueError):
    pass


def _spec(directory):
    with open(os.path.join(directory, "task.json")) as f:
        spec = json.load(f)
    system, console = SYSTEMS.get(spec["system"]), CONSOLES.get(spec["console"])
    if not system or spec["console"] not in system.consoles or spec["core"] != console.core:
        raise InvalidTask("unsupported combination of system, core and console")
    if console.needs_bios != (spec["bios"] is not None):
        raise InvalidTask(f"{spec['console']} tasks {'need' if console.needs_bios else 'have no'} bios")
    for name in ("rom", "bios"):
        if spec[name] and os.path.basename(spec[name]["file"]) != spec[name]["file"]:
            raise InvalidTask(f"{name} must be a file name, not a path")
    size = spec.setdefault("payload_size", system.payload_size)
    if size > system.payload_size:
        raise InvalidTask(f"payload_size can't be over the standard {system.payload_size}")
    if size < system.payload_size and not spec.get("payload_size_reason"):
        raise InvalidTask(f"a payload_size under the standard {system.payload_size} needs a payload_size_reason")
    try:
        system.payload(size, 0, 0)
    except ValueError as e:
        raise InvalidTask(str(e)) from None
    return spec


def _check(name, data, entry):
    if sha1(data) != entry["sha1"].lower():
        raise InvalidTask(f"wrong {name}: SHA-1 is {sha1(data)}, but the task needs {entry['sha1']}")
    return data


@dataclass(frozen=True)
class Task:
    id: str
    system: str
    core: str
    console: str
    rom: bytes
    bios: bytes | None
    rom_file: str
    rom_name: str | None  # Name, region and revision are the task author's, from No-Intro.
    region: str | None
    revision: str | None
    payload_size: int
    result_addr: int
    max_frames: int
    directory: str
    title: str = ""  # The game's name, for videos.
    payload_size_reason: str | None = None  # Why it is under the console's standard size.
    solve_timeout: int = 600  # Seconds, per payload.

    @classmethod
    def load(cls, directory):
        """Load a complete task directory, checking the ROM and BIOS against task.json."""
        spec = _spec(directory)
        spec["rom_file"] = spec["rom"]["file"]
        spec["rom_name"] = spec["rom"].get("name")
        for name in ("region", "revision"):
            spec[name] = spec["rom"].get(name)
        for name in ("rom", "bios"):
            if spec[name]:
                with open(os.path.join(directory, spec[name]["file"]), "rb") as f:
                    spec[name] = _check(name, f.read(), spec[name])
        spec["result_addr"] = int(spec["result_addr"], 16)
        return cls(directory=directory, **spec)

    def open(self):
        return SYSTEMS[self.system].open(self.rom, self.bios, self.console)

    def definition(self):
        """What defines a run on this task, apart from the movie and payload."""
        return {
            "task": self.id,
            "emulator": f"BizHawk {BIZHAWK_VERSION}",
            "core": self.core,
            "console": self.console,
            "sync_settings": CONSOLES[self.console].sync,
            "rom_name": self.rom_name,
            "region": self.region,
            "revision": self.revision,
            "rom_sha1": sha1(self.rom),
            # Without one, BizHawk uses the open replacement built into it.
            "bios_sha1": sha1(self.bios) if self.bios else None,
            "start": "power-on, blank save data",
            "payload_size": self.payload_size,
            "standard_payload_size": SYSTEMS[self.system].payload_size,
            "payload_size_reason": self.payload_size_reason,
        }


def prepare(definition, output, rom, bios=None):
    """Combine a task definition with the ROM and BIOS you supply."""
    spec = _spec(definition)
    given = {"rom": rom, "bios": bios}
    data = {}
    for name, path in given.items():
        if (path is None) != (spec[name] is None):
            raise InvalidTask(f"this task {'needs' if spec[name] else 'does not take'} --{name}")
        if path:
            with open(path, "rb") as f:
                data[spec[name]["file"]] = _check(name, f.read(), spec[name])
    os.makedirs(output)
    for name, content in data.items():
        with open(os.path.join(output, name), "wb") as f:
            f.write(content)
    shutil.copyfile(os.path.join(definition, "task.json"), os.path.join(output, "task.json"))
