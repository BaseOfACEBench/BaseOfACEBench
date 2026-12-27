"""PlayStation games with CD audio and several discs, from every region.

psx_discs.py make <build_disc.py> <discs.bin> <program name> <folder>    two discs with the test program
psx_discs.py play <folder> <console> <bios> <movie.bk2> <memory.txt>     use them, and write all of RAM

The caller plays the movie in BizHawk too, and compares its memory.
"""

import random
import struct
import subprocess
import sys
from pathlib import Path

SECTOR = 2352
LOG, LOG_END, NEXT = 0x80040000, 0x80140000, 0x80020000


def audio(sectors, pitch):
    """A square wave in stereo, which differs on each side."""
    count = sectors * SECTOR // 4
    return b"".join(struct.pack("<2h", 9000 if i // pitch % 2 else -9000, i % 20000 - 10000) for i in range(count))


def make(build_disc, program, name, folder):
    folder = Path(folder)
    folder.mkdir()
    subprocess.run([sys.executable, build_disc, program, folder / "disc 1 (Track 1).bin", name], check=True)
    data = (folder / "disc 1 (Track 1).bin").read_bytes()
    # The usual way: one file per track. The gap before a track is at the start of its file.
    (folder / "disc 1 (Track 2).bin").write_bytes(bytes(150 * SECTOR) + audio(500, 50))
    (folder / "disc 1 (Track 3).bin").write_bytes(audio(200, 90))
    (folder / "disc 1.cue").write_text(
        'FILE "disc 1 (Track 1).bin" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n'
        'FILE "disc 1 (Track 2).bin" BINARY\n  TRACK 02 AUDIO\n    INDEX 00 00:00:00\n    INDEX 01 00:02:00\n'
        'FILE "disc 1 (Track 3).bin" BINARY\n  TRACK 03 AUDIO\n    INDEX 01 00:00:00\n')
    # Copy protection changes the subcode of some sectors. These are 200-229 in track 2.
    first = len(data) // SECTOR + 150 + 200 + 150
    bcd = lambda n: n // 10 * 16 + n % 10
    places = [(n // 75 // 60, n // 75 % 60, n % 75) for n in range(first, first + 30)]
    (folder / "disc 1.sbi").write_bytes(b"SBI\0" + b"".join(bytes([*map(bcd, p), 3, 1, 2, 3]) for p in places))
    # Another way: one file, and a gap that isn't in it.
    (folder / "disc 2.bin").write_bytes(data + audio(300, 20) + audio(300, 30) + audio(100, 40))
    time = lambda n: f"{n // 75 // 60:02}:{n // 75 % 60:02}:{n % 75:02}"
    start = len(data) // SECTOR
    (folder / "disc 2.cue").write_text(
        'FILE "disc 2.bin" BINARY\n  TRACK 01 MODE2/2352\n    INDEX 01 00:00:00\n'
        f'  TRACK 02 AUDIO\n    PREGAP 00:02:00\n    INDEX 01 {time(start)}\n'
        f'  TRACK 03 AUDIO\n    INDEX 00 {time(start + 300)}\n    INDEX 01 {time(start + 400)}\n'
        f'  TRACK 04 AUDIO\n    FLAGS DCP\n    INDEX 01 {time(start + 600)}\n')
    (folder / "game.m3u").write_text("disc 1.cue\ndisc 2.cue\n")


def play(folder, console, bios, movie, memory):
    from acekit.bk2 import CONSOLES, InvalidMovie, read_movie, write_movie
    from acekit.psx import OPEN_TRAY, PlayStation, discs, insert, sticks

    rom = discs(Path(folder) / "disc 1.cue", Path(folder) / "disc 2.cue")
    bios = Path(bios).read_bytes()
    mask = CONSOLES[console].mask
    pick = random.Random(1)
    moves = [mask("analog"), 0] + [sticks(*(pick.randrange(256) for _ in range(4))) | pick.randrange(1 << 16) for _ in range(40)]
    inputs = [0] * 1100 + moves + [OPEN_TRAY] + [0] * 60 + [insert(1)] + [0] * 700     # Now disc 2.
    inputs += [OPEN_TRAY] + [0] * 20 + [insert(None)] + [0] * 60 + [OPEN_TRAY, insert(0)] + [0] * 500
    inputs += [mask("reset")] + [0] * 100
    write_movie(movie, inputs, rom, console, bios)
    data = Path(movie).read_bytes()
    assert read_movie(data, rom, console, 10**6, bios) == inputs
    try:
        write_movie(movie + ".bad", [insert(2)], rom, console, bios)
        raise AssertionError("wrote a movie with a third disc")
    except ValueError:
        pass
    try:
        read_movie(data, discs(Path(folder) / "disc 1.cue"), console, 10**6, bios)
        raise AssertionError("disc 2 went into a game with one disc")
    except InvalidMovie:
        pass

    with PlayStation(rom, bios, console=console) as psx:
        loud = False
        for part in inputs[:1000]:
            psx.frame(part)
            loud |= any(psx.audio())
        began = psx.nanoseconds
        psx.play(inputs[1000:-101])
        rate = len(inputs[1000:-101]) / (psx.nanoseconds - began) * 1e9
        assert abs(rate - psx.FPS) < 0.5, f"{rate} frames per second"
        end = int.from_bytes(psx.read(NEXT, 4), "little")
        assert LOG < end < LOG_END, "the program did not run, or logged too much"
        records = [r for r in struct.iter_unpack("3B13s", psx.read(LOG, end - LOG))]
        said = lambda command: [answer[:size] for c, kind, size, answer in records if c == command and kind == 3]
        tracks = said(0x13)
        assert [t[1:] for t in tracks] == [b"\1\3", b"\1\4", b"\1\3"], tracks
        # Where the lead-out and the tracks start, in seconds. Disc 1 has no track 4, so that is an error.
        first, second = [15, 2, 6, 12], [15, 2, 6, 11, 14]
        assert [int(answer[1:].hex()) for answer in said(0x14)] == first + second + first
        positions = [p for p in said(0x11) if len(p) == 8]
        assert {p[0] for p in positions} >= {2, 3}, "track 2 did not play to its end"
        assert loud, "no CD audio"
        pads = {r[3][2:9] for r in records if r[0] == 0xFF}
        assert len(pads) > 40, "the pad was not read"
        psx.play(inputs[-101:])
        psx.frame(0, 120)
        Path(memory).write_text(psx.read(0x80000000, 0x200000).hex() + "\n")
    print(f"{console}: {len(records)} records, {len(positions)} positions, {len(pads)} pad answers")


{"make": make, "play": play}[sys.argv[1]](*sys.argv[2:])
