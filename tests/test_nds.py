"""Properties of the DS library that grading and rendering rely on."""

import struct
import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.nds import ARM7, NintendoDS, touch
from acekit.task import Task

COMBO, ON_DONE, PAYLOAD, MAILBOX = 0x02100100, 0x02100140, 0x02200000, 0x02300000
ARM7_CODE = range(0x02380000, 0x02380200)
X, LID_OPEN, LID_CLOSE, POWER = 1 << 10, 1 << 13, 1 << 14, 1 << 15


def everything(nds):
    ram = nds.read(0x02000000, 0x400000), nds.read(ARM7 | 0x037F8000, 0x18000)
    return ram, nds.registers(), nds.pixels(), nds.audio(), nds.nanoseconds


task = Task.load(sys.argv[1])
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)

# Following every instruction must not change what the console does.
with NintendoDS(task.rom) as plain, NintendoDS(task.rom, trace=True) as traced:
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace()
    seen = traced.trace(65536)
    assert {a & ~ARM7 for a in seen if a & ARM7} <= set(ARM7_CODE) and any(a & ARM7 for a in seen)
    assert any(not a & ARM7 for a in seen) and not any(a in ARM7_CODE for a in seen)
    assert 58 < n / (plain.nanoseconds / 1e9) < 61, "the clock is wrong"

    state = plain.save_state()
    plain.frame(0xFFF, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(0xFFF, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with NintendoDS(task.rom) as nds:
    nds.play(inputs[:420])

    def rest(masks):
        nds.play(masks)
        return everything(nds)

    waits = [forked(rest, inputs[420:]), forked(rest, [0xFF] * 80)]
    mine = rest(inputs[420:])
    first, second = (wait() for wait in waits)
    assert first == mine != second, "copies affected each other"

# Watches: the ARM9 overwrites the hijacked pointer, then runs the loader and the payload.
with NintendoDS(task.rom) as nds:
    nds.watch_write(ON_DONE)
    nds.watch_write(MAILBOX)
    nds.watch_exec(COMBO)
    nds.watch_exec(PAYLOAD + 0x400000)  # Another name of the same memory.
    nds.play(inputs)
    nds.frame()
    hits = nds.hits()
    write = [h for h in hits if h.kind == "write" and h.addr == ON_DONE][-1]
    assert not write.on_arm7 and write.r1 == COMBO and write.r2 == ON_DONE - COMBO, write
    assert [h.addr for h in hits if h.kind == "exec"][:2] == [COMBO, PAYLOAD]
    assert all(h.pc == h.addr + 8 and not h.on_arm7 and not h.thumb for h in hits if h.kind == "exec")
    mail = [h for h in hits if h.addr == MAILBOX]
    assert mail and all(h.on_arm7 and h.arm7_pc - 8 in ARM7_CODE for h in mail)

# The touch screen, X and the lid, as the game's ARM7 program sees them. Main RAM is lost at Power.
with NintendoDS(task.rom) as nds:
    def mail(mask, frames=3):
        nds.frame(mask, frames)
        return struct.unpack("<3H", nds.read(MAILBOX, 6))

    nds.frame(0, 60)
    keys, *_ = mail(0)
    assert keys & 0xC1 == 0x41, f"{keys:#x}"  # X and the pen are up, and the lid is open.
    for x, y in ((0, 0), (255, 191), (17, 100)):
        keys, across, down = mail(touch(x, y))
        assert (keys & 0x40, across, down) == (0, 16 * x, 16 * y), (x, y, hex(keys), across, down)
    assert mail(X)[0] & 0x41 == 0x40
    assert mail(LID_CLOSE)[0] & 0x80 and mail(0)[0] & 0x80 and not mail(LID_OPEN)[0] & 0x80
    nds.write(0x02200000, b"KEEP")
    nds.write(ARM7 | 0x03800000, b"ARM7")
    assert nds.read(0x02600000, 4) == nds.read(ARM7 | 0x02200000, 4) == b"KEEP"
    assert nds.read(ARM7 | 0x03800000, 4) == b"ARM7" != nds.read(0x03800000, 4)
    nds.frame(POWER)
    assert nds.read(0x02200000, 4) == bytes(4)

# ROMs that BizHawk would run on another machine are refused, not run differently.
encrypted = bytearray(task.rom + bytes(0x4000))
struct.pack_into("<I", encrypted, 0x20, 0x4000)
for bad in (b"", task.rom[:0x1800], bytes(encrypted)):
    try:
        NintendoDS(bad)
    except ValueError as e:
        print("refused:", e)
    else:
        raise AssertionError("accepted a bad ROM")
print("both processors, tracing, states, copies, watches, touch and power hold")
