"""Properties of the WonderSwan library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie, write_movie
from acekit.grade import forked
from acekit.task import Task
from acekit.wonderswan import WonderSwan, upright

COMBO, ON_DONE, PAYLOAD, WORK = 0x1100, 0x1120, 0x1800, 0x2000

task = Task.load(sys.argv[1])
color = task.console == "WSC"
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)
assert upright(task.rom) == color  # That is how these two test games are made.
press = 0x7FF << 11 if color else 0x7FF


def start(**more):
    return WonderSwan(task.rom, task.console, **more)


def machine(ws):
    return ws.read(0, 0x10000), ws.registers(), ws.pixels()


def everything(ws):
    return *machine(ws), ws.audio(), ws.nanoseconds


# Following every instruction must not change what the console does.
with start() as plain, start(trace=True) as traced:
    assert (plain.WIDTH, plain.HEIGHT) == ((144, 224) if color else (224, 144))
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()
    assert len(plain.pixels()) == plain.WIDTH * plain.HEIGHT * 4
    # A frame has 159 lines of 256 cycles. The clock is as fine as one sample of sound.
    assert abs(plain.nanoseconds - plain.frames * 159 * 256 * 10**9 / 3072000) < 10**9 / 44100

    # A state has everything but the sound that is still to come out.
    state = plain.save_state()
    plain.frame(press, 5)
    after = machine(plain)
    plain.load_state(state)
    plain.frame(press, 5)
    assert machine(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with start() as ws:
    ws.play(inputs[:420])

    def rest(masks):
        ws.play(masks)
        return everything(ws)

    waits = [forked(rest, inputs[420:]), forked(rest, [press & ~(0x200 | 0x200 << 11)] * 80)]
    mine = rest(inputs[420:])
    first, second = (wait() for wait in waits)
    assert first == mine != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, and the hit names the instruction.
with start() as ws:
    ws.watch_write(ON_DONE)
    ws.watch_exec(PAYLOAD)
    ws.watch_exec(COMBO)
    ws.play(inputs)
    ws.frame()
    hits = ws.hits()
    before = [h for h in hits if h.kind == "write" and h.addr == ON_DONE][-1]
    assert before.pc >= 0xF0000 and before.cs == 0xF000 and before.pc == 0xF0000 + before.ip, before
    assert ws.read(before.pc, 2) == b"\x88\x87" and before.bx == ON_DONE - COMBO, before  # mov [bx + combo], al
    loader, payload = ([h for h in hits if h.kind == "exec" and h.addr == a][0] for a in (COMBO, PAYLOAD))
    assert (loader.pc, loader.cs, loader.ip) == (COMBO, 0, COMBO)
    assert (payload.pc, payload.di, payload.cx) == (PAYLOAD, PAYLOAD + 64, 0)

# Only the buttons for the way that the game is played do something. RAM doesn't survive Power.
with start() as ws:
    other = press >> 11 if color else press << 11
    ws.frame(0, 60)
    ws.frame(other, 2)
    assert ws.read(0x1000, 2) == bytes(2)
    ws.frame(press, 2)
    assert ws.read(0x1000, 2) == b"\xff\x07"
    ws.write(WORK, b"KEEP")
    ws.frame(0, 2)
    assert ws.read(WORK, 4) == b"KEEP"
    ws.frame(ws.POWER)
    ws.frame(0, 60)
    assert ws.read(WORK, 4) == bytes(4)
    # The ends of memory: the last bytes of the ROM, and nothing after them.
    assert ws.read(0xFFFF0, 32) == task.rom[-16:] + ws.read(0, 16)
print("tracing, states, copies, watches and buttons hold")
