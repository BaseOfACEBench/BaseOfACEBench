"""Write a game that notes the console's region, and then counts as fast as it can, so that the length of a frame shows.

snes_timer.py <rom>
"""

import sys

code = bytes([
    0x78, 0x18, 0xFB, 0xE2, 0x30,             # sei; clc; xce; sep #$30
    0xAF, 0x3F, 0x21, 0x00,                   # lda.l $00213F: bit 4 is set on a console of 50 Hz
    0x8F, 0x10, 0x00, 0x7E, 0xC2, 0x30,       # sta.l $7E0010; rep #$30
    0xEE, 0x12, 0x00, 0xD0, 0xFB,             # loop: inc $0012; bne loop
    0xEE, 0x14, 0x00, 0x80, 0xF6,             # inc $0014; bra loop
])
rom = bytearray(code.ljust(0x8000, b"\0"))
rom[0x7FC0:0x7FDC] = b"REGION TIMER".ljust(21) + bytes([0x20, 0, 5, 0, 1, 0, 0])
rom[0x7FE0:0x8000] = b"\x00\x80" * 16         # Every vector is $8000.
rom[0x7FDC:0x7FE0] = b"\xFF\xFF\x00\x00"
total = sum(rom) & 0xFFFF
rom[0x7FDC:0x7FE0] = (total ^ 0xFFFF).to_bytes(2, "little") + total.to_bytes(2, "little")
with open(sys.argv[1], "wb") as f:
    f.write(rom)
