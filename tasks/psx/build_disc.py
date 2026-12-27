"""build_disc.py <program.bin> <out.bin> [name]: put a PlayStation program, loaded at 0x80010000, on a bootable disc.

The image has one data track, with 2352 bytes per sector. Emulators take the console's region from the program's
name: SLUS_ is North American (as are other names), SLES_ European and SLPS_ Japanese.
"""
import struct
import sys
import zlib

LOAD = 0x80010000
BLOCK = 2048

# Error detection and correction, as every data sector has. See ECMA-130, annexes A and B.
DOUBLE = [i << 1 ^ (0x11D if i & 0x80 else 0) for i in range(256)]
HALVE = [0] * 256
for i, double in enumerate(DOUBLE):
    HALVE[i ^ double] = i


def edc(data):
    value = 0
    for byte in data:
        value ^= byte
        for _ in range(8):
            value = value >> 1 ^ (0xD8018001 if value & 1 else 0)
    return struct.pack("<I", value)


def parity(data, columns, rows, across, down):
    first, second = bytearray(), bytearray()
    for column in range(columns):
        at, a, b = (column >> 1) * across + (column & 1), 0, 0
        for _ in range(rows):
            a, b = DOUBLE[a ^ data[at]], b ^ data[at]
            at = (at + down) % (columns * rows)
        a = HALVE[DOUBLE[a] ^ b]
        first.append(a)
        second.append(a ^ b)
    return bytes(first + second)


def sector(number, data, last=False):
    bcd = [n // 10 * 16 + n % 10 for n in ((number + 150) // 75 // 60, (number + 150) // 75 % 60, number % 75)]
    body = bytes([0, 0, 0x89 if last else 0x08, 0]) * 2 + data.ljust(BLOCK, b"\0")
    body += edc(body)
    body += parity(bytes(4) + body, 86, 24, 2, 86)
    body += parity(bytes(4) + body, 52, 43, 86, 88)
    return b"\0" + b"\xff" * 10 + b"\0" + bytes([*bcd, 2]) + body


def both(form, value):
    """A number in both byte orders, as ISO 9660 has them."""
    return struct.pack("<" + form, value) + struct.pack(">" + form, value)


def record(name, block, size, folder=False):
    entry = both("I", block) + both("I", size) + bytes([126, 1, 1, 0, 0, 0, 0, 2 if folder else 0, 0, 0])
    entry += both("H", 1) + bytes([len(name)]) + name + b"\0" * (~len(name) & 1)
    return bytes([len(entry) + 2, 0]) + entry


def filler(size, crc):
    """Zeros, then 4 bytes that give the whole this CRC-32."""
    state = crc ^ 0xFFFFFFFF
    for _ in range(32):  # What the state was 4 bytes earlier.
        state = (state ^ 0xEDB88320) << 1 | 1 if state >> 31 else state << 1
    return bytes(size - 4) + struct.pack("<I", state ^ zlib.crc32(bytes(size - 4)) ^ 0xFFFFFFFF)


name = sys.argv[3].encode() if len(sys.argv) > 3 else b"GAME.EXE"
program = open(sys.argv[1], "rb").read()
program = program.ljust(-(-len(program) // BLOCK) * BLOCK, b"\0")
exe = struct.pack("<8s8x8I", b"PS-X EXE", LOAD, 0, LOAD, len(program), 0, 0, 0, 0)
exe = (exe + struct.pack("<2I", 0x801FFF00, 0)).ljust(BLOCK, b"\0") + program
config = b"BOOT = cdrom:\\" + name + b";1\r\nTCB = 4\r\nEVENT = 10\r\nSTACK = 801FFF00\r\n"

PATHS, ROOT, CONFIG, EXE = 18, 20, 21, 22
root = record(b"\0", ROOT, BLOCK, True) + record(b"\1", ROOT, BLOCK, True)
root += record(name + b";1", EXE, len(exe)) + record(b"SYSTEM.CNF;1", CONFIG, len(config))
end = EXE + len(exe) // BLOCK
volume = b"\1CD001\1\0" + b"PLAYSTATION".ljust(32) + b"OVERRUN".ljust(32) + bytes(8) + both("I", end) + bytes(32)
volume += both("H", 1) * 2 + both("H", BLOCK) + both("I", 10)
volume += struct.pack("<2I", PATHS, 0) + struct.pack(">2I", PATHS + 1, 0) + record(b"\0", ROOT, BLOCK, True)
volume += b" " * 623 + b"0" * 16 + b"\0" + (b"0" * 16 + b"\0") * 3 + b"\1"
blocks = {
    16: volume, 17: b"\xffCD001\1",
    PATHS: struct.pack("<BBIH2x", 1, 0, ROOT, 1), PATHS + 1: struct.pack(">BBIH2x", 1, 0, ROOT, 1),
    ROOT: root, CONFIG: config,
}
blocks |= {EXE + i: exe[i * BLOCK:][:BLOCK] for i in range(len(exe) // BLOCK)}
if name.startswith(b"SLP"):
    # Mednafen only takes a disc as Japanese with this text, and what has the CRC of Sony's logo.
    blocks[4] = b"Licensed  by".rjust(22) + b"Sony Computer Entertainment Inc.".rjust(42)
    logo = filler(0x3278, 0x0069C087)
    blocks |= {5 + i: logo[i * BLOCK:][:BLOCK] for i in range(-(-len(logo) // BLOCK))}
LAST = (16, 17, PATHS, PATHS + 1, ROOT, CONFIG, end - 1)
with open(sys.argv[2], "wb") as out:
    for number in range(end + 150):  # Drives read ahead, so data can't be at the very end.
        out.write(sector(number, blocks.get(number, b""), number in LAST))
