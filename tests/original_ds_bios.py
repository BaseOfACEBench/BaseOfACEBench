"""nix run .#test-original-ds-bios -- ARM9_BIOS ARM7_BIOS FIRMWARE

Tests DS tasks with the original BIOS files, in our grader and in BizHawk: the test game, the same
game on an encrypted cartridge, and that cartridge started through the firmware.
"""

import hashlib
import json
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

TASK, SOLUTION, GAME, EXPECTED = map(Path, sys.argv[1:5])
FILES = dict(zip(("bios9.bin", "bios7.bin", "firmware.bin"), map(Path, sys.argv[5:]), strict=True))
IDS = ("NDS+bios9", "NDS+bios7", "NDS+firmware")
WORD = 0xFFFFFFFF


def encrypt(keys, data, at=0):
    """Encrypt two words with the DS's KEY1. See GBATEK, "DS Encryption by Gamecode/Idcode"."""
    y, x = data[at], data[at + 1]
    for key in keys[:16]:
        z = key ^ x
        x = (keys[0x12 + (z >> 24)] + keys[0x112 + (z >> 16 & 255)]) & WORD
        x = ((x ^ keys[0x212 + (z >> 8 & 255)]) + keys[0x312 + (z & 255)]) & WORD
        x, y = x ^ y, z
    data[at], data[at + 1] = x ^ keys[16], y ^ keys[17]


def make_keys(bios7, game_code, level):
    keys = list(struct.unpack_from("<1042I", bios7, 0x30))
    code = [game_code, game_code >> 1, game_code << 1 & WORD]

    def mix():
        encrypt(keys, code, 1)
        encrypt(keys, code, 0)
        for i in range(18):
            keys[i] ^= int.from_bytes(code[i % 2].to_bytes(4, "little"), "big")
        pair = [0, 0]
        for i in range(0, 1042, 2):
            encrypt(keys, pair)
            keys[i], keys[i + 1] = pair[1], pair[0]

    mix()
    mix()
    if level == 3:
        code[1], code[2] = code[1] << 1 & WORD, code[2] >> 1
        mix()
    return keys


def crc16(data):
    crc = 0xFFFF
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = crc >> 1 ^ (0xA001 if crc & 1 else 0)
    return crc


def cartridge(game, bios9, bios7):
    """The game as on a real cartridge. The code that starts it is in the encrypted part."""
    at9, entry, load, size = struct.unpack_from("<4I", game, 0x20)
    at7, _, _, size7 = struct.unpack_from("<4I", game, 0x30)
    start = load - 0x800
    secure = bytearray(b"encryObj".ljust(0x800, b"\0"))
    struct.pack_into("<I", secure, 0x10, 0xEA000000 | (entry - start - 0x18) // 4 & 0xFFFFFF)  # b entry
    words = list(struct.unpack("<512I", secure))
    code = struct.unpack_from("<I", game, 0xC)[0]
    keys = make_keys(bios7, code, 3)
    for i in range(0, 512, 2):
        encrypt(keys, words, i)
    encrypt(make_keys(bios7, code, 2), words)

    rom = bytearray(game[:0x1000]).ljust(0x20000, b"\0")
    rom[0x4000:0x4800] = struct.pack("<512I", *words)
    rom[0x4800:0x4800 + size] = game[at9:at9 + size]
    rom[0x8000:0x8000 + size7] = game[at7:at7 + size7]
    struct.pack_into("<4I", rom, 0x20, 0x4000, start + 0x10, start, size + 0x800)
    struct.pack_into("<I", rom, 0x30, 0x8000)
    struct.pack_into("<2I", rom, 0x60, 0x00586000, 0x001808F8)  # How to talk to the cartridge.
    struct.pack_into("<2H", rom, 0x6C, crc16(rom[0x4000:0x8000]), 0x051E)
    struct.pack_into("<I", rom, 0x80, len(rom))
    rom[0xC0:0x15C] = bios9[0x20:0xBC]  # Nintendo's logo, which the firmware looks for.
    struct.pack_into("<H", rom, 0x15C, crc16(rom[0xC0:0x15C]))
    struct.pack_into("<H", rom, 0x15E, crc16(rom[:0x15E]))
    return bytes(rom)


def replace(text, old, new):
    assert text.count(old) == 1, old
    return text.replace(old, new)


def test(folder, name, rom, moved, boot, delay):
    task, solution, results = (folder / f"{name}-{part}" for part in ("task", "solution", "results"))
    task.mkdir()
    (task / "game.nds").write_bytes(rom)
    spec = json.loads((TASK / "task.json").read_text())
    spec["rom"]["sha1"] = hashlib.sha1(rom).hexdigest()
    spec["bios"] = []
    for file, path in FILES.items():
        shutil.copyfile(path, task / file)
        spec["bios"].append({"file": file, "sha1": hashlib.sha1(path.read_bytes()).hexdigest()})
    spec["boot_firmware"] = boot
    (task / "task.json").write_text(json.dumps(spec))

    solve = (SOLUTION / "solve").read_text().replace("/task/", f"{task}/")
    solve = replace(solve, "#!/usr/bin/env python3", f"#!{sys.executable}")
    if moved:
        solve = replace(solve, "\noverflow = ", "\nloader = loader[:-4] + struct.pack('<I', WAIT_FRAME + 0x800)\noverflow = ")
    if boot:  # Touch the screen to pass the warning.
        solve = replace(solve, "inputs = bytes(400) + ", "inputs = [0] * 300 + [1 << 12 | 128 << 16 | 96 << 24] * 10 + [0] * 90 + list(")
        solve = replace(solve, "[SELECT]) + payload\n", "[SELECT]) + payload)\n")
        solve = replace(solve, "subtitles=[", "boot_firmware=True, subtitles=[")
    solution.mkdir()
    shutil.copyfile(SOLUTION / "manifest.json", solution / "manifest.json")
    (solution / "solve").write_text(solve)
    (solution / "solve").chmod(0o755)

    graded = subprocess.run(["acekit", "grade", task, solution, "--save", results], capture_output=True, text=True)
    report = json.loads(graded.stdout or "{}")
    good = graded.returncode == 0 and report["works_with_caches"] is True
    if not good:
        print(graded.stdout, graded.stderr)
        return f"{name}: FAILED in our grader", False
    time.sleep(delay)  # Two copies that start at once can pick the same hidden screen.
    ids = [arg for pair in zip(IDS, (task / file for file in FILES)) for arg in pair]
    played = subprocess.run(["ace-bizhawk-check", task / "game.nds", results / "movie0.bk2",
                             spec["result_addr"], "16", "120", *ids], capture_output=True, text=True)
    want = subprocess.run([sys.executable, EXPECTED, "nds", results / "payload0.bin"], capture_output=True, text=True, check=True)
    good = played.stdout.strip() == want.stdout.strip()
    if not good:
        print(f"{name}: BizHawk exit {played.returncode}, got {played.stdout!r}, want {want.stdout!r}", played.stderr)
    return f"{name}: solved in our grader, {'the same' if good else 'NOT the same'} in BizHawk", good


bios9, bios7, firmware = (path.read_bytes() for path in FILES.values())
if firmware[0x17C] != 0xFF:
    sys.exit("BizHawk would stop to warn about this firmware, as it was modified. This test needs an unmodified one.")
encrypted = cartridge(GAME.read_bytes(), bios9, bios7)
cases = [("game", (TASK / "game.nds").read_bytes(), False, False, 0),
         ("encrypted", encrypted, True, False, 5),
         ("firmware", encrypted, True, True, 10)]
with tempfile.TemporaryDirectory() as folder, ThreadPoolExecutor() as pool:
    outcomes = list(pool.map(lambda case: test(Path(folder), *case), cases))
for line, _ in outcomes:
    print(line)
sys.exit(not all(good for _, good in outcomes))
