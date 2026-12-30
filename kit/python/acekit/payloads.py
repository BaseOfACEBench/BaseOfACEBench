"""Random payloads whose effect can only be predicted by running them. See kit/src/payloads.rs."""

from dataclasses import dataclass

from . import _native
from ._native import MAX_SIZE, MAX_TRIALS, MIN_TRIALS, RESULT_LEN  # noqa: F401


@dataclass(frozen=True)
class Payload:
    code: bytes
    expected: bytes


def sm83(size, payload_addr, result_addr):
    """Game Boy machine code that mixes a random key into RESULT_LEN output bytes."""
    return Payload(*_native.payload("gameboy", size, payload_addr, result_addr))


def m68k(size, payload_addr, result_addr):
    """The same for the Genesis: position-independent 68000 code."""
    return Payload(*_native.payload("genesis", size, payload_addr, result_addr))


def arm(size, payload_addr, result_addr):
    """The same for the Game Boy Advance: position-independent ARM (not Thumb) code."""
    return Payload(*_native.payload("gba", size, payload_addr, result_addr))


def mos6502(size, payload_addr, result_addr):
    """The same for the NES. Its code only works at `payload_addr`."""
    return Payload(*_native.payload("nes", size, payload_addr, result_addr))


def huc6280(size, payload_addr, result_addr):
    """The same for the PC Engine. Its code only works at `payload_addr`."""
    return Payload(*_native.payload("pce", size, payload_addr, result_addr))


def tlcs900h(size, payload_addr, result_addr):
    """The same for the Neo Geo Pocket Color. Its code only works at `payload_addr`, with any register bank."""
    return Payload(*_native.payload("ngpc", size, payload_addr, result_addr))


def wdc65816(size, payload_addr, result_addr):
    """The same for the SNES, for either processor. Its code only works at `payload_addr`."""
    return Payload(*_native.payload("snes", size, payload_addr, result_addr))


def mips(size, payload_addr, result_addr):
    """The same for the PlayStation. Its code only works at `payload_addr`.

    The CPU caches code: if it recently ran other code at this address, it can still run parts of that.
    """
    return Payload(*_native.payload("psx", size, payload_addr, result_addr))


def sh2(size, payload_addr, result_addr):
    """The same for the Saturn: position-independent SH-2 code, for an address that is a multiple of 4."""
    return Payload(*_native.payload("saturn", size, payload_addr, result_addr))


def vr4300(size, payload_addr, result_addr):
    """The same for the Nintendo 64. Its code only works at `payload_addr`.

    The CPU caches code and data apart from each other, so code that was just written may not be what it runs.
    """
    return Payload(*_native.payload("n64", size, payload_addr, result_addr))


def v30mz(size, payload_addr, result_addr):
    """The same for the WonderSwan. Its code only works at `payload_addr`, with any segment registers."""
    return Payload(*_native.payload("wonderswan", size, payload_addr, result_addr))


def z80(size, payload_addr, result_addr):
    """The same for the Master System and Game Gear. Its code only works at `payload_addr`."""
    return Payload(*_native.payload("sms", size, payload_addr, result_addr))


def trials(make, size, payload_addr, result_addr):
    """Payloads as the grader makes them: together they use every byte value, if they can."""
    system = {sm83: "gameboy", m68k: "genesis", arm: "gba", mos6502: "nes", huc6280: "pce", sh2: "saturn", tlcs900h: "ngpc", mips: "psx", vr4300: "n64", wdc65816: "snes",
              v30mz: "wonderswan", z80: "sms"}[make]
    return [Payload(*made) for made in _native.trials(system, size, payload_addr, result_addr)]
