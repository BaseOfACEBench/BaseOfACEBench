#!/usr/bin/env python3
"""Generate avatar.svg, the Base of ACE mark for GitHub and YouTube.

It is an input log of 0xACE. The columns are three frames, left to right: A, C
and E. The rows are four buttons, highest bit at the top. A large dot is a press,
a pill is a button held across frames, and a small dot is a button not pressed.

    python3 build_avatar.py && resvg avatar.svg avatar.png

Keep everything inside the centred 640 px circle, because YouTube crops to one.
"""
from itertools import groupby
from pathlib import Path

DIGITS = (0xA, 0xC, 0xE)
BACKGROUND, PRESSED, IDLE = "#d8f34e", "#12382f", "#b3cf38"
COLUMN, ROW = 146, 132  # Distances between centres.
DOT, SMALL = 118, 52  # Diameters.


def pill(x, y, width, height, colour):
    return (f'<rect x="{x}" y="{y}" width="{width}" height="{height}" '
            f'rx="{height // 2}" fill="{colour}"/>')


shapes = [f'<rect x="0" y="0" width="800" height="800" fill="{BACKGROUND}"/>']
for row in range(4):
    y = 224 + row * ROW
    pressed = [digit >> (3 - row) & 1 for digit in DIGITS]
    for held, frames in groupby(range(len(DIGITS)), key=lambda i: pressed[i]):
        frames = list(frames)
        if held:
            width = DOT + (len(frames) - 1) * COLUMN
            shapes.append(pill(254 + frames[0] * COLUMN - DOT // 2, y - DOT // 2, width, DOT, PRESSED))
        else:
            shapes += [pill(254 + i * COLUMN - SMALL // 2, y - SMALL // 2, SMALL, SMALL, IDLE)
                       for i in frames]

(Path(__file__).resolve().parent / "avatar.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 800 800" width="800" height="800" role="img">\n'
    "<title>Base of ACE</title>\n" + "\n".join(shapes) + "\n</svg>\n")
