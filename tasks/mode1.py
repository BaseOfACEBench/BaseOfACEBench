"""What discs of several consoles are made of: mode 1 data sectors, and audio."""
import struct

# Error detection and correction, as every data sector has. See ECMA-130, annexes A and B.
DOUBLE = [i << 1 ^ (0x11D if i & 0x80 else 0) for i in range(256)]
HALVE = [0] * 256
for i, double in enumerate(DOUBLE):
    HALVE[i ^ double] = i
EDC = []
for value in range(256):
    for _ in range(8):
        value = value >> 1 ^ (0xD8018001 if value & 1 else 0)
    EDC.append(value)


def edc(data):
    value = 0
    for byte in data:
        value = value >> 8 ^ EDC[(value ^ byte) & 0xFF]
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


def sector(number, data):
    """One of 2352 bytes. `number` is where it is on the disc, without the 2 seconds before the first track."""
    minute, second, frame = (number + 150) // 75 // 60, (number + 150) // 75 % 60, number % 75
    head = b"\0" + b"\xff" * 10 + b"\0" + bytes([n // 10 * 16 + n % 10 for n in (minute, second, frame)]) + b"\1"
    body = head + data
    body += edc(body) + bytes(8)
    body += parity(body[12:], 86, 24, 2, 86)
    return body + parity(body[12:], 52, 43, 86, 88)


def sectors(data, first=0):
    """Data as sectors in a row."""
    return b"".join(sector(first + i, data[i * 2048:][:2048].ljust(2048, b"\0")) for i in range(-(-len(data) // 2048)))


def tone(count):
    """This many sectors of a quiet square wave."""
    high, low = (struct.pack("<2h", level, level) * 50 for level in (1500, -1500))
    return ((high + low) * (count * 6))[:count * 2352]
