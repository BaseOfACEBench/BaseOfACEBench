"""Properties of the PlayStation library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.psx import PlayStation, sticks
from acekit.task import Task

RAM, RAM_SIZE, SCRATCHPAD, ON_DONE, PAYLOAD = 0x80000000, 0x200000, 0x1F800000, 0x80020140, 0x80030000
ANALOG, RESET, POWER, STICKS = 1 << 16, 1 << 17, 1 << 18, 0x80020010


def everything(psx):
    return (psx.read(RAM, RAM_SIZE), psx.read(SCRATCHPAD, 1024), psx.registers(), psx.pixels(), psx.audio(),
            psx.nanoseconds)


task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)

# Following every instruction must not change what the console does. This also has two
# consoles open at once, which share an address range.
with PlayStation(task.rom, task.bios) as plain, PlayStation(task.rom, task.bios, trace=True) as traced:
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert n % 20 and n < len(inputs) - 5 or everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()

    state = plain.save_state()
    plain.frame(0xFF00, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(0xFF00, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with PlayStation(task.rom, task.bios) as psx, PlayStation(task.rom, task.bios) as alone:
    psx.play(inputs[:520])
    alone.play(inputs[:520])

    def rest(masks):
        for mask in masks:
            psx.frame(mask)
        return everything(psx)

    same, other = inputs[520:], [0xFF00] * 300
    waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
    mine = rest(same)
    alone.play(same)
    first, second, third = (wait() for wait in waits)
    assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer.
with PlayStation(task.rom, task.bios) as psx:
    psx.watch_write(ON_DONE)
    psx.watch_exec(PAYLOAD)
    psx.play(inputs)
    psx.frame()
    hits = psx.hits()
    assert {h.kind for h in hits} == {"write", "exec"} and hits[-1].addr == PAYLOAD == hits[-1].pc
    assert ON_DONE in [h.addr for h in hits if h.kind == "write"]

# The CPU runs old code from its instruction cache. The payload only counts if the new code runs.
OTHER = bytes.fromhex("00000000 feff0010 00000000")  # Not what the loop has.
with PlayStation(task.rom, task.bios) as psx:
    psx.play(inputs)
    psx.frame(0, 10)  # The payload now runs a loop.
    loop = psx.registers()["pc"] & ~7
    psx.watch_exec(loop)
    psx.frame()
    assert psx.hits(), "not where the loop is"
    psx.write(loop, OTHER)
    psx.watch_payload(loop, OTHER)
    psx.frame(0, 5)
    assert psx.hits() and not psx.payload_entered(), "old code counted as the payload"

# Every copy of RAM is the same memory. Neither Reset nor Power keeps it.
with PlayStation(task.rom, task.bios) as psx:
    for button in (RESET, POWER):
        psx.frame(0, 60)
        psx.write(0x801F0000, b"KEEP")
        assert psx.read(0x001F0000, 4) == psx.read(0xA01F0000, 4) == psx.read(0x807F0000, 4) == b"KEEP"
        psx.write(SCRATCHPAD + 16, b"FAST")
        assert psx.read(0x9F800010, 4) == b"FAST"
        assert psx.read(0xBFC00000, 64) == task.bios[:64]
        psx.frame(button)
        assert psx.read(0x801F0000, 4) == bytes(4)

# The game only sees the sticks in analog mode. The core rounds places over 128 down by one.
with PlayStation(task.rom, task.bios) as psx:
    places = dict(left_x=0, left_y=255, right_x=77, right_y=200)
    psx.play(inputs[:500])
    psx.frame(sticks(**places), 5)
    assert psx.read(STICKS, 4) == bytes(4)
    psx.frame(ANALOG)
    psx.frame(0, 5)
    assert psx.read(STICKS, 4) == bytes([128] * 4)
    psx.frame(sticks(**places), 5)
    assert psx.read(STICKS, 4) == bytes([77, 199, 0, 254])

# A console refuses a disc from another region.
try:
    PlayStation(task.rom, task.bios, console="PSX_EU")
    raise AssertionError("a European console took an American disc")
except ValueError as e:
    assert "PSX_US" in str(e), e
print("tracing, states, copies, watches, the cache, resets and sticks hold")
