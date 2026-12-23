"""Reference solution. Never include this directory in an agent image."""

import json
import sys

from acekit.submission import to_runs

SELECT, START = 0x40, 0x80
PAYLOAD_ADDR = 0xD000


def symbols(path):
    out = {}
    for line in open(path):
        line = line.split(";")[0].split()
        if len(line) == 2:
            out[line[1]] = int(line[0].split(":")[1], 16)
    return out


sym = symbols(sys.argv[1])
wait = sym["WaitFrame"]
# Bootstrapper: read one byte per frame from the controller, then jump to it.
loader = bytes([
    0x21, PAYLOAD_ADDR & 0xFF, PAYLOAD_ADDR >> 8,   # ld hl, PAYLOAD_ADDR
    0xCD, wait & 0xFF, wait >> 8,                   # loop: call WaitFrame
    0x22,                                           # ld [hl+], a
    0xCB, 0x75,                                     # bit 6, l
    0x28, 0xF8,                                     # jr z, loop
    0xC3, PAYLOAD_ADDR & 0xFF, PAYLOAD_ADDR >> 8,   # jp PAYLOAD_ADDR
])
combo = sym["wCombo"]
overflow = loader.ljust(32, b"\0") + bytes([combo & 0xFF, combo >> 8])
assert SELECT not in overflow, "SELECT on its own would end the recording early"

frames = bytes(400) + bytes([START]) + overflow + bytes([SELECT])
json.dump({
    "recording": to_runs(frames),
    "payload_addr": PAYLOAD_ADDR,
    "encoder": [{"bits": [1 << i for i in range(8)]}],
}, sys.stdout)
