"""Properties of the Nintendo 64 library that grading and rendering rely on."""

import struct
import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.n64 import Nintendo64, pads
from acekit.task import Task

RAM, STATE, PADS, ON_DONE, COLOR, PAYLOAD = 0x80000000, 0x80200000, 0xA0200010, 0x80200140, 0xA0300000, 0x80280000
RESET, POWER, START = 1 << 6, 1 << 7, 0x1000


def everything(n64):
    # The program, its variables and the payload, and not the 8 MiB of RAM.
    return (n64.read(RAM, 0x1000), n64.read(STATE, 0x2000), n64.read(PAYLOAD, 0x200), n64.registers(), n64.pixels(),
            n64.audio(), n64.nanoseconds)


task = Task.load(sys.argv[1])
rom = task.rom
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), rom, task.console, task.max_frames, task.bios)
press = pads(0xFF3F, 80, -80, 0xFF3F, -128, 127)

# Following every instruction must not change what the console does. This also has two consoles open at once.
with Nintendo64(rom) as plain, Nintendo64(rom, trace=True) as traced:
    assert len(plain.pixels()) == plain.WIDTH * plain.HEIGHT * 4
    for n, mask in enumerate(inputs + [0] * 30):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert plain.read(RAM, 0x800000) == traced.read(RAM, 0x800000)
    assert not plain.trace() and traced.trace()

    state = plain.save_state()
    plain.frame(press, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(press, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with Nintendo64(rom) as n64, Nintendo64(rom) as alone:
    n64.play(inputs[:290])
    alone.play(inputs[:290])

    def rest(masks):
        n64.play(masks)
        return everything(n64)

    same, other = inputs[290:], [press] * 200
    waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
    mine = rest(same)
    alone.play(same)
    first, second, third = (wait() for wait in waits)
    assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, through another view of RAM than the one that is watched.
with Nintendo64(rom) as n64:
    n64.watch_write(ON_DONE)
    n64.watch_exec(PAYLOAD)
    n64.play(inputs)
    n64.frame()
    hits = n64.hits()
    write = [h for h in hits if h.kind == "write"][-1]
    assert write.addr == ON_DONE and n64.read(write.pc, 4) == bytes.fromhex("a1220000") and write.t1 == 0xA0200140, write
    assert hits[-1].kind == "exec" and hits[-1].addr == PAYLOAD == hits[-1].pc, hits[-1]

    # The CPU runs old code from its instruction cache. The payload only counts if the new code runs.
    n64.frame(0, 10)  # The payload now runs a loop.
    loop, other = n64.registers()["pc"] & ~7, bytes.fromhex("00000000 1000fffe 00000000")
    n64.watch_exec(loop)
    n64.frame()
    assert n64.hits(), "not where the loop is"
    n64.write(loop, other)
    assert n64.read(loop, 12) == n64.read(loop | 0x20000000, 12) == other
    n64.watch_payload(loop, other)
    n64.frame(0, 5)
    assert n64.hits() and not n64.payload_entered(), "old code counted as the payload"

# What the game gets from the pads: the buttons as they are in the mask, and the sticks.
with Nintendo64(rom) as n64:
    n64.frame(0, 60)
    for bit in (n for n in range(16) if n not in (6, 7)):
        for first, second in ((1 << bit, 0), (0, 1 << bit)):
            n64.frame(pads(first, buttons2=second), 2)
            assert struct.unpack(">HxxHxx", n64.read(PADS, 8)) == (first, second), (bit, n64.read(PADS, 8).hex())
        n64.frame(pads(0x2000), 2)  # Stop what Start began.
        n64.frame(0, 40)
    for places in ((-128, 127, 1, -1), (80, -80, -128, 127), (0, 0, 0, 0)):
        x, y, x2, y2 = places
        n64.frame(pads(x=x, y=y, x2=x2, y2=y2), 2)
        assert struct.unpack(">xxbbxxbb", n64.read(PADS, 8)) == places
    # The pad itself takes these three to mean that the stick is in the middle now.
    n64.frame(pads(0x1030, x=50), 2)
    assert n64.read(PADS, 4) == bytes.fromhex("00b00000")
    n64.frame(pads(0x0F00), 2)
    assert n64.read(PADS, 2) == b"\0\0", "a pad can't press opposite directions"

# Reset keeps RAM, and Power doesn't.
with Nintendo64(rom) as n64:
    for button, kept in ((RESET, b"KEEP"), (POWER, bytes(4))):
        n64.frame(0, 60)
        n64.write(0x80700000, b"KEEP")
        assert n64.read(0xA0700000, 4) == n64.read(0x80700000, 4) == b"KEEP"
        n64.frame(button)
        assert n64.read(0x80700000, 4) == kept, (button, n64.read(0x80700000, 4))
    assert n64.read(0xB0000000, 4) == rom[:4] and n64.read(0x00000000, 4) == bytes(4)

# The whole picture has one color, which is gray until the recording starts, and then red.
with Nintendo64(rom) as n64:
    for frames, mask, gray in ((60, 0, True), (5, pads(START), False)):
        n64.frame(mask, frames)
        at = (240 * 640 + 320) * 4
        blue, green, red = n64.pixels()[at:at + 3]
        assert red > 100 and (blue == green == red) == gray, (red, green, blue)


def program(*words):
    """The game with other code, which starts at 0x80000400."""
    return rom[:0x1000] + struct.pack(f">{len(words)}I", *words).ljust(0x100000, b"\0")


def mtc0(register, value):
    return [0x3C080000 | value >> 16, 0x35080000 | value & 0xFFFF, 0x40880000 | register << 11]


# Hits name RAM the same way when a game reaches it through address translation: here 0x00400000 is 0x00300000.
code = [0xAF190100, 0x1000FFFF, 0]                                        # sw t9, 0x100(t8); b .; nop
mapped = program(
    0x3C09A030, *(w for i, c in enumerate(code) for w in (0x3C080000 | c >> 16, 0x35080000 | c & 0xFFFF, 0xAD280000 | i * 4)),
    *mtc0(0, 0), *mtc0(10, 0x00400000), *mtc0(2, 0x300 << 6 | 0x17), *mtc0(3, 1), *mtc0(5, 0), 0x42000002, 0, 0, 0, 0,
    0x3C180040, 0x03000008, 0x24190ACE)                                   # lui t8, 0x40; jr t8; li t9, 0xACE
with Nintendo64(mapped) as n64:
    n64.watch_exec(0x80300000)
    n64.watch_write(0x80300100)
    n64.frame(0, 60)
    hits = n64.hits()
    assert [(h.kind, h.addr, h.pc) for h in hits[:2]] == [("exec", 0x80300000, 0x400000), ("write", 0x80300100, 0x400000)], hits[:2]
    assert n64.read(0x00400100, 4) == n64.read(0xA0300100, 4) == b"\0\0\x0a\xce"


def refused(rom, console, reason):
    try:
        Nintendo64(rom, console).close()
    except ValueError as e:
        assert reason in str(e), e
        return True
    return False


europe = rom[:0x3E] + b"P" + rom[0x3F:]
assert refused(rom, "N64_EU", "N64_US") and refused(europe, "N64_US", "N64_EU") and not refused(rom, "N64_JP", "")
assert refused(b"".join(rom[i:i + 2][::-1] for i in range(0, 0x2000, 2)), "N64_US", ".z64") and refused(b"", "N64_US", "4 KiB")
with Nintendo64(europe, "N64_EU") as n64:
    n64.frame(0, 60)
    assert len(n64.pixels()) == 640 * 576 * 4 and 0.9 < n64.nanoseconds / 1e9 * 50 / 60 < 1.3, n64.nanoseconds
print("tracing, states, copies, watches, the cache, pads, resets and address translation hold")
