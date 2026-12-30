"""build_disc.py <program.bin> <folder>: put a PC Engine program for $4000 on a disc.

The disc has an audio track first, as real ones do, and then a data track. Makes game.cue and its two .bin files.
"""
import pathlib
import sys

SECTORS = 4
START, LOAD = 2, 0x4000


def ipl(program):
    """The IPL information block, which says what the System Card loads."""
    block = START.to_bytes(3, "big") + bytes([SECTORS]) + LOAD.to_bytes(2, "little") * 2 + bytes([0, 1, 2, 3, 4])
    block = block.ljust(0x20, b"\0") + b"PC Engine CD-ROM SYSTEM\0" + b"BaseOfACEBench".ljust(50) + b"OVERRUN".ljust(16)
    return block.ljust(2048, b"\0")


def main():
    # mode1 makes sectors with their error correction. It is shared with other consoles.
    sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[2]))
    from mode1 import sectors, tone

    program, folder = pathlib.Path(sys.argv[1]).read_bytes(), pathlib.Path(sys.argv[2])
    assert len(program) == SECTORS * 2048
    audio = tone(300)
    first = len(audio) // 2352 + 150
    data = bytes(2048) + ipl(program) + program
    (folder / "game (Track 1).bin").write_bytes(audio)
    # Drives read ahead, so data can't be at the very end.
    (folder / "game (Track 2).bin").write_bytes(sectors(data.ljust(300 * 2048, b"\0"), first))
    (folder / "game.cue").write_text(
        'FILE "game (Track 1).bin" BINARY\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n'
        'FILE "game (Track 2).bin" BINARY\n  TRACK 02 MODE1/2352\n    PREGAP 00:02:00\n    INDEX 01 00:00:00\n')


main()
