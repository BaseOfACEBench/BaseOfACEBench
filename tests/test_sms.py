"""Properties of the Master System and Game Gear library that grading and rendering rely on."""

import sys

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.sms import MasterSystem
from acekit.task import Task

RAM, RAM_SIZE, JOY, COMBO, ON_DONE, PAYLOAD = 0xC000, 0x2000, 0xC010, 0xC100, 0xC120, 0xC800

task = Task.load(sys.argv[1])
gear = task.console.startswith("GG")
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)
press = 0x7F if gear else 0xFFF
pause = 0x40 if gear else 0x1000


def start(rom=task.rom, console=task.console, **more):
    return MasterSystem(rom, console, **more)


def everything(sms):
    return sms.read(RAM, RAM_SIZE), sms.registers(), sms.pixels(), sms.audio(), sms.nanoseconds


# Following every instruction must not change what the console does. This also has two consoles open at once.
with start() as plain, start(trace=True) as traced:
    assert (plain.WIDTH, plain.HEIGHT) == ((160, 144) if gear else (256, 224))
    assert len(plain.pixels()) == plain.WIDTH * plain.HEIGHT * 4
    for n, mask in enumerate(inputs + [0] * 60):
        plain.frame(mask)
        traced.frame(mask)
        assert everything(plain) == everything(traced), f"differs at frame {n}"
    assert not plain.trace() and traced.trace()

    state = plain.save_state()
    plain.frame(press, 5)
    after = everything(plain)
    plain.load_state(state)
    plain.frame(press, 5)
    assert everything(plain) == after, "loading a state changed the outcome"

# A copy of the process must have its own console, and leave the original alone.
with start() as sms, start() as alone:
    sms.play(inputs[:420])
    alone.play(inputs[:420])

    def rest(masks):
        sms.play(masks)
        return everything(sms)

    same, other = inputs[420:], [press] * 300
    waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
    mine = rest(same)
    alone.play(same)
    first, second, third = (wait() for wait in waits)
    assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, and the hit names the instruction.
with start() as sms:
    sms.watch_write(ON_DONE + 0x2000)  # The same memory as ON_DONE.
    sms.watch_exec(PAYLOAD)
    sms.watch_exec(COMBO)
    sms.play(inputs)
    sms.frame()
    hits = sms.hits()
    write = [h for h in hits if h.kind == "write"][-1]
    assert write.addr == write.hl == ON_DONE and sms.read(write.pc) == b"\x70", write  # ld (hl), b
    loader, payload = ([h for h in hits if h.kind == "exec" and h.addr == a][0] for a in (COMBO, PAYLOAD))
    assert loader.pc == loader.hl == COMBO and payload.pc == PAYLOAD, (loader, payload)
    assert payload.hl == PAYLOAD + 64 and payload.bc >> 8 == 0, payload

# What the console reads. Work RAM is there twice, and doesn't survive Power.
with start() as sms:
    sms.frame(0, 60)
    for bit in range(6 if gear else 12):
        sms.frame(1 << bit, 2)
        # The second pad's port has 4 buttons, and then bits that say nothing was pressed.
        assert int.from_bytes(sms.read(JOY, 2), "little") & 0xFFF == 1 << bit, bit
        sms.frame(0, 2)
    sms.write(0xDE00, b"KEEP")
    sms.frame(0, 2)
    assert sms.read(0xDE00, 4) == sms.read(0xFE00, 4) == b"KEEP"
    sms.frame(sms.POWER)
    sms.frame(0, 60)
    assert sms.read(0xDE00, 4) == bytes(4)

# Pause interrupts the Master System's processor, even with interrupts off. On the Game Gear, Start is only a button.
with start() as sms:
    sms.watch_exec(0x0066)
    sms.frame(0, 60)
    assert not sms.hits()
    sms.frame(pause, 5)
    assert len(sms.hits()) == (0 if gear else 1)

# RAM in the cartridge: it starts as $FF, and Power erases it.
code = bytes([0xF3, 0x3E, 0x08, 0x32, 0xFC, 0xFF,         # di; ld a, 8; ld ($FFFC), a
              0x21, 0x00, 0x80, 0x7E, 0x32, 0x00, 0xC0,   # ld hl, $8000; ld a, (hl); ld ($C000), a
              0x36, 0x42, 0x18, 0xFE])                    # ld (hl), $42; jr $
with start(code.ljust(0x10000, b"\0")) as sms:
    sms.watch_write(0x8000)
    sms.frame(0, 5)
    assert sms.read(0x8000) == b"\x42" and sms.read(0xC000) == b"\xff" and sms.hits()[0].pc == 13
    sms.frame(sms.POWER)
    sms.frame(0, 5)
    assert sms.read(0xC000) == b"\xff"

if not gear:
    # The European console has more lines per frame, and the Japanese one starts with other values in RAM.
    with start(console="SMS_EU") as eu, start(console="SMS_JP") as jp:
        eu.frame(0, 100)
        jp.frame(0, 100)
        assert abs(eu.nanoseconds - 100 / eu.FPS * 10**9) < 10 and 49 < eu.FPS < 50
        assert eu.read(0xDE00) == b"\0" and jp.read(0xDE00) == b"\xf0"
print("tracing, states, copies, watches, buttons and memory hold")
