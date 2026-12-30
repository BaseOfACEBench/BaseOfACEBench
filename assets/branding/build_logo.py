#!/usr/bin/env python3
"""Generate the "Base of ACE" logo family, one costume per console.

    nix shell --impure --expr 'with import <nixpkgs> {}; [ resvg (python3.withPackages (p: [ p.shapely ])) ]' \\
        -c python3 build_logo.py [--previews DIR]

Writes base-of-ace-<id>-{light,dark}.svg and strip-<id>.svg next to this file.
Each console is a module with build(theme) -> (viewBox, svg body); logokit.py
holds what they share. To add a console, write its module and list it below.
"""
import argparse
import subprocess
import sys
from pathlib import Path

sys.dont_write_bytecode = True

import gameboy
import gba
import gbc
import genesis
import gg
import n64
import nds
import nes
import ngpc
import pce
import pcecd
import psx
import saturn
import segacd
import sgx
import sms
import snes
import tg16
import wonderswan
import wsc
from logokit import document, strip

HERE = Path(__file__).resolve().parent
CONSOLES = {"gba": gba, "gameboy": gameboy, "gbc": gbc, "snes": snes, "genesis": genesis, "sms": sms, "gg": gg,
            "n64": n64, "nds": nds, "nes": nes, "psx": psx, "pce": pce, "tg16": tg16, "sgx": sgx,
            "pcecd": pcecd, "segacd": segacd, "saturn": saturn, "ngpc": ngpc,
            "wonderswan": wonderswan, "wsc": wsc}


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path, default=HERE)
    ap.add_argument("--previews", type=Path, help="also render the strips to PNG here (needs resvg)")
    args = ap.parse_args()
    for name, console in CONSOLES.items():
        for theme in ("light", "dark"):
            box, body = console.build(theme)
            (args.out / f"base-of-ace-{name}-{theme}.svg").write_text(document(box, body))
        source = args.out / f"strip-{name}.svg"
        source.write_text(strip(box, body))  # the strip wears the dark theme
        print(f"{name:8} aspect {box[2] / box[3]:.2f}")
        if args.previews:
            subprocess.run(["resvg", source, args.previews / f"strip-{name}.png"], check=True)


if __name__ == "__main__":
    main()
