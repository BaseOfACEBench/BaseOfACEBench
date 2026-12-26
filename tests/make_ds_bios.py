"""make_ds_bios.py FREEBIOS OUT: BIOS files and firmware for a DS, without anything of Nintendo's."""

import pathlib
import sys

source, out = map(pathlib.Path, sys.argv[1:])
for cpu, mark in ((9, b"BaseOfACE test 9"), (7, b"BaseOfACE test 7")):
    bios = (source / f"drastic_bios_arm{cpu}.bin").read_bytes()
    assert not any(bios[-16:])
    (out / f"bios{cpu}.bin").write_bytes(bios[:-16] + mark)
# The emulator fills in the settings. It only needs to know where they are.
firmware = bytearray(b"\xFF" * 0x20000)
firmware[:0x20] = bytes(0x20)
firmware[0x1D] = 0x20  # DS Lite
firmware[0x20:0x22] = (0x1FE00 >> 3).to_bytes(2, "little")
(out / "firmware.bin").write_bytes(firmware)
