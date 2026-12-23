"""Random payloads whose effect can only be predicted by running them."""

import random
import secrets
import struct
from dataclasses import dataclass

RESULT_LEN = 16
MAX_SIZE = 4096  # What the emulator libraries can compare.
MIN_TRIALS, MAX_TRIALS = 3, 8


@dataclass(frozen=True)
class Payload:
    code: bytes
    expected: bytes


def sm83(size, payload_addr, result_addr, rng=secrets):
    """Game Boy machine code that mixes a random key into RESULT_LEN output bytes."""
    key = rng.token_bytes(RESULT_LEN)
    seed = rng.token_bytes(1)[0]
    head = bytes([
        0xF3,                                         # di
        0x21, 0, 0,                                   # ld hl, key
        0x11, result_addr & 0xFF, result_addr >> 8,   # ld de, result
        0x0E, RESULT_LEN,                             # ld c, RESULT_LEN
        0x3E, seed,                                   # ld a, seed
        0xAE,                                         # loop: xor [hl]
        0x07,                                         # rlca
        0x86,                                         # add a, [hl]
        0x23,                                         # inc hl
        0x12,                                         # ld [de], a
        0x13,                                         # inc de
        0x0D,                                         # dec c
        0x20, 0xF7,                                   # jr nz, loop
        0x18, 0xFE,                                   # jr @
    ])
    key_addr = payload_addr + len(head)
    code = head[:2] + bytes([key_addr & 0xFF, key_addr >> 8]) + head[4:] + key
    if len(code) > size:
        raise ValueError("payload size too small")
    code += rng.token_bytes(size - len(code))

    a, expected = seed, bytearray()
    for k in key:
        a ^= k
        a = (a << 1 | a >> 7) & 0xFF
        a = (a + k) & 0xFF
        expected.append(a)
    return Payload(code, bytes(expected))


def m68k(size, payload_addr, result_addr, rng=secrets):
    """The same for the Genesis: position-independent 68000 code."""
    key = rng.token_bytes(RESULT_LEN)
    seed = int.from_bytes(rng.token_bytes(4), "big")
    code = struct.pack(
        ">2H 2H HI HI H 5H 2H H",
        0x46FC, 0x2700,          # move.w #0x2700, sr     (interrupts off)
        0x41FA, 0x0020,          # lea key(pc), a0
        0x43F9, result_addr,     # lea result_addr, a1
        0x203C, seed,            # move.l #seed, d0
        0x7203,                  # moveq #3, d1
        0x2418,                  # loop: move.l (a0)+, d2
        0xB580,                  # eor.l d2, d0
        0xEB98,                  # rol.l #5, d0
        0xD082,                  # add.l d2, d0
        0x22C0,                  # move.l d0, (a1)+
        0x51C9, 0xFFF4,          # dbra d1, loop
        0x60FE,                  # bra.s .
    ) + key
    if len(code) > size:
        raise ValueError("payload size too small")
    code += rng.token_bytes(size - len(code))
    return Payload(code, _mixed(seed, struct.unpack(">4I", key), ">I"))


def arm(size, payload_addr, result_addr, rng=secrets):
    """The same for the Game Boy Advance: position-independent ARM (not Thumb) code."""
    key = rng.token_bytes(RESULT_LEN)
    seed = int.from_bytes(rng.token_bytes(4), "little")
    code = struct.pack(
        "<16I",
        0xE3A00404,              # mov r0, #0x04000000
        0xE3A01000,              # mov r1, #0
        0xE5801208,              # str r1, [r0, #0x208]   (interrupts off)
        0xE28F202C,              # adr r2, key
        0xE59F3020,              # ldr r3, =result_addr
        0xE59F4020,              # ldr r4, =seed
        0xE3A05004,              # mov r5, #4
        0xE4926004,              # loop: ldr r6, [r2], #4
        0xE0244006,              # eor r4, r4, r6
        0xE0864DE4,              # add r4, r6, r4, ror #27
        0xE4834004,              # str r4, [r3], #4
        0xE2555001,              # subs r5, r5, #1
        0x1AFFFFF9,              # bne loop
        0xEAFFFFFE,              # b .
        result_addr, seed,
    ) + key
    if len(code) > size:
        raise ValueError("payload size too small")
    code += rng.token_bytes(size - len(code))

    return Payload(code, _mixed(seed, struct.unpack("<4I", key), "<I"))


def _mixed(a, key, order):
    expected = b""
    for k in key:
        a ^= k
        a = (a << 5 | a >> 27) & 0xFFFFFFFF
        a = (a + k) & 0xFFFFFFFF
        expected += struct.pack(order, a)
    return expected


class _Unused:
    """Random bytes that prefer values not used yet, and repeat one per payload."""

    def __init__(self):
        self.values = list(range(256))
        random.SystemRandom().shuffle(self.values)
        self.repeat = True

    def token_bytes(self, n):
        out = [self.values.pop() if self.values else secrets.randbelow(256) for _ in range(n)]
        if n > 1 and self.repeat:  # Some exploits can't enter the same byte twice in a row.
            self.values.append(out[-1])
            out[-1], self.repeat = out[-2], False
        return bytes(out)


def trials(make, size, payload_addr, result_addr):
    """Payloads that together use every byte value, if MAX_TRIALS of them can.

    An exploit that can't enter some value would otherwise pass by luck.
    """
    rng, made = _Unused(), []
    while len(made) < MIN_TRIALS or (rng.values and len(made) < MAX_TRIALS):
        rng.repeat = True
        made.append(make(size, payload_addr, result_addr, rng))
        rng.values = [v for v in rng.values if v not in made[-1].code]
    return made
