"""Random payloads whose effect can only be predicted by running them."""

import secrets
from dataclasses import dataclass

RESULT_LEN = 16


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
