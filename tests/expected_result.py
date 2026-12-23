"""Predict a payload's result from its bytes, independently of any emulator."""
import sys

code = open(sys.argv[1], "rb").read()
a, out = code[10], bytearray()
for k in code[22:38]:
    a ^= k
    a = (a << 1 | a >> 7) & 0xFF
    a = (a + k) & 0xFF
    out.append(a)
print(out.hex())
