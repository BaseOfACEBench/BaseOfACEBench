"""Predict a payload's result from its bytes, independently of any emulator."""
import struct
import sys

code = open(sys.argv[2], "rb").read()
out = bytearray()
if sys.argv[1] in ("gameboy", "nes", "ngpc", "pce", "sms", "snes", "wonderswan"):
    seed, first = {"gameboy": (10, 22), "nes": (9, 29), "ngpc": (15, 34), "pce": (5, 25), "sms": (10, 21), "snes": (15, 38), "wonderswan": (19, 38)}[sys.argv[1]]
    a = code[seed]
    for k in code[first : first + 16]:
        a ^= k
        a = (a << 1 | a >> 7) & 0xFF
        a = (a + k) & 0xFF
        out.append(a)
else:
    # Where the seed and key are, and the byte order.
    seed, first, order = (16, 38, ">") if sys.argv[1] == "genesis" else (60, 64, "<")
    if sys.argv[1] == "n64":
        code, first, order = code[:60] + code[22:24] + code[26:28] + code[64:], 88, ">"
    if sys.argv[1] == "psx":     # The seed is in two instructions.
        code, first = code[:60] + code[28:30] + code[24:26] + code[64:], 88
    if sys.argv[1] == "saturn":
        seed, first, order = 48, 52, ">"
    a, *key = struct.unpack(order + "5I", code[seed : seed + 4] + code[first : first + 16])
    for k in key:
        a ^= k
        a = (a << 5 | a >> 27) & 0xFFFFFFFF
        a = (a + k) & 0xFFFFFFFF
        out += struct.pack(order + "I", a)
print(out.hex())
