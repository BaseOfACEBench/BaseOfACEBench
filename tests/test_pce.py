"""Properties of the PC Engine library that grading and rendering rely on."""

import hashlib
import os
import pathlib
import sys
import tempfile
import zlib

from acekit.bk2 import read_movie
from acekit.grade import forked
from acekit.pce import PcEngine
from acekit.task import Task

RAM, JOY, COLOR, PAYLOAD = 0x2000, 0x2000, 0x2006, 0x3000

task = Task.load(sys.argv[1])
sgx = task.console == "SGX"
COMBO = 0x4000 if sgx else 0x2200
ON_DONE = COMBO + 32
with open(sys.argv[2], "rb") as f:
    inputs = read_movie(f.read(), task.rom, task.console, task.max_frames, task.bios)
press = 0xFFFFFFFFFF


def start(rom=task.rom, console=task.console, **more):
    return PcEngine(rom, console, **more)


def everything(pce):
    return pce.read(RAM, 0x4000), pce.registers(), pce.pixels(), pce.audio(), pce.nanoseconds


def refused(rom, console, reason):
    try:
        start(rom, console).close()
    except Exception as e:
        assert reason in str(e) or reason in str(e.__cause__), e
        return True
    return False


# Following every instruction must not change what the console does. This also has two consoles open at once.
with start() as plain, start(trace=True) as traced:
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
with start() as pce, start() as alone:
    pce.play(inputs[:420])
    alone.play(inputs[:420])

    def rest(masks):
        pce.play(masks)
        return everything(pce)

    same, other = inputs[420:], [press] * 300
    waits = [forked(rest, same), forked(rest, other), forked(rest, same)]
    mine = rest(same)
    alone.play(same)
    first, second, third = (wait() for wait in waits)
    assert first == third == mine == everything(alone) != second, "copies affected each other"

# Watches: the overflow writes the hijacked pointer, and the hit names the instruction.
with start() as pce:
    pce.watch_write(ON_DONE)
    pce.watch_exec(PAYLOAD)
    pce.watch_exec(COMBO)
    pce.play(inputs)
    pce.frame()
    hits = pce.hits()
    write = [h for h in hits if h.kind == "write"][-1]
    assert write.addr == ON_DONE and pce.read(write.pc) == b"\x9d" and write.x == 32, write  # sta combo,x
    loader, payload = ([h for h in hits if h.kind == "exec" and h.addr == a][0] for a in (COMBO, PAYLOAD))
    assert loader.pc == COMBO and payload.pc == PAYLOAD and payload.x == 64, (loader, payload)
    assert [payload.mpr0, payload.mpr1, payload.mpr2, payload.mpr7] == [0xFF, 0xF8, 0xF9, 0]

# What the console reads. RAM doesn't survive Power. Only the SuperGrafx has more than 8 KiB.
with start() as pce:
    pce.frame(0, 60)
    for bit in range(16):
        pce.frame(1 << bit, 2)
        assert int.from_bytes(pce.read(JOY, 2), "little") == 1 << bit, bit
        pce.frame(0, 2)
    pce.write(0x3E00, b"KEEP")
    pce.frame(0, 2)
    assert pce.read(0x3E00, 4) == b"KEEP" and pce.read(0x5E00, 4) == (bytes(4) if sgx else b"KEEP")
    pce.frame(pce.POWER)
    pce.frame(0, 60)
    assert pce.read(0x3E00, 4) == bytes(4)

# The whole picture has the color of the background, which is blue until the recording starts, and then red.
with start() as pce:
    for frames, mask, want in ((60, 0, (255, 0, 0)), (5, 0x100, (0, 0, 255))):
        pce.frame(mask, frames)
        colors = {pce.pixels()[i:i + 3] for i in range(0, len(pce.pixels()), 4)}
        assert len(colors) == 1 and all((a > 40) == (b > 0) for a, b in zip(*colors, want)), colors


def program(code):
    """A HuCard of 8 KiB that starts with this code, at $E000."""
    return bytes(code).ljust(0x1FFE, b"\0") + b"\x00\xe0"


# Save memory: only for the games that BizHawk knows to need it. It survives Power.
save = program([0x78, 0xA9, 0xF8, 0x53, 0x02, 0xA9, 0xF7, 0x53, 0x08,    # sei; RAM at $2000; save memory at $6000
                0xAD, 0x00, 0x60, 0x8D, 0x00, 0x22,                      # lda $6000; sta $2200
                0xAD, 0x20, 0x60, 0x8D, 0x01, 0x22,                      # lda $6020; sta $2201
                0xA9, 0x42, 0x8D, 0x20, 0x60, 0x80, 0xFE])               # lda #$42; sta $6020; bra *
with start(save) as pce:
    pce.frame(0, 5)
    assert pce.read(0x2200, 2) == b"\xff\xff" and pce.read(0x6020) == b"\xff"
real = pathlib.Path(os.environ["ACEKIT_TURBONYMA"])
with tempfile.TemporaryDirectory() as folder:
    for name in ("turbo.wbx", "libwaterboxhost.so"):
        os.symlink(real / name, os.path.join(folder, name))
    with open(os.path.join(folder, "save-memory.txt"), "w") as f:
        f.write(hashlib.md5(save).hexdigest().upper() + "\n")
    os.environ["ACEKIT_TURBONYMA"] = folder
    with start(save) as pce:
        pce.frame(0, 5)
        assert pce.read(0x2200, 2) == b"H\0" and pce.read(0x6020) == b"\x42"
        pce.frame(pce.POWER)
        pce.frame(0, 5)
        assert pce.read(0x2200, 2) == b"H\x42"
    os.environ["ACEKIT_TURBONYMA"] = str(real)

# The core knows this checksum as that of a SuperGrafx game. Find 4 bytes that give it.
want, body = 0x3B13AF61, program([0x80, 0xFE])[:-4]
rows = [zlib.crc32(body + (1 << bit).to_bytes(4, "little")) ^ zlib.crc32(body + bytes(4)) for bit in range(32)]
basis = {}
for bit, row in enumerate(rows):
    used = 1 << bit
    for top, (value, uses) in basis.items():
        if row >> top & 1:
            row, used = row ^ value, used ^ uses
    top = row.bit_length() - 1
    basis = {t: (v ^ row, u ^ used) if v >> top & 1 else (v, u) for t, (v, u) in basis.items()} | {top: (row, used)}
left, tail = want ^ zlib.crc32(body + bytes(4)), 0
for top, (value, uses) in basis.items():
    if left >> top & 1:
        left, tail = left ^ value, tail ^ uses
known = body + tail.to_bytes(4, "little")
assert zlib.crc32(known) == want
assert refused(known, "PCE", "SuperGrafx") and not refused(known, "SGX", "")
assert refused(bytes(512) + task.rom, task.console, "extra 512 bytes")
assert refused(b"\0" * 100, task.console, "8 KiB")
print("tracing, states, copies, watches, buttons and memory hold")
