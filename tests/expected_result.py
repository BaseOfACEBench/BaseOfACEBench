"""Predict a payload's result from its bytes, independently of any emulator."""
import struct
import sys

code = open(sys.argv[2], "rb").read()
out = bytearray()
if sys.argv[1] == "gameboy":
    a = code[10]
    for k in code[22:38]:
        a ^= k
        a = (a << 1 | a >> 7) & 0xFF
        a = (a + k) & 0xFF
        out.append(a)
else:
    # Where the seed and key are, and the byte order.
    seed, first, order = (16, 38, ">") if sys.argv[1] == "genesis" else (60, 64, "<")
    a, *key = struct.unpack(order + "5I", code[seed : seed + 4] + code[first : first + 16])
    for k in key:
        a ^= k
        a = (a << 5 | a >> 27) & 0xFFFFFFFF
        a = (a + k) & 0xFFFFFFFF
        out += struct.pack(order + "I", a)
print(out.hex())
