"""Game Gear costume: wide rounded letters that lean, beside a piece of a color screen.

The screen's red, green and blue parts are 0xACE as in the avatar: three frames of four buttons.
"""
import math

from logokit import bounds, path, place, poly, set_line

SLANT = math.tan(math.radians(12))
T, H = 21, 19              # stem and bar weight
W = 88
R, RI = 30, 11             # outer and inner corners
M0, M1 = 41, 59            # middle bar

THEMES = {
    # letters, then the parts of the screen: lit, and dark
    "light": ("#23242b", ("#ea1c2c", "#12a64a", "#1b57e0"), ("#f6cdd0", "#c9e9d5", "#cbd8f8")),
    "dark": ("#eceef4", ("#ff3442", "#22c862", "#3d78ff"), ("#43191f", "#123a24", "#182a55")),
}


def B():
    i = W - T
    return [poly((0, 0, 6), (W - 3, 0, R - 4), (W - 3, 45, 14), (W - 12, 50), (W, 55, 14), (W, 100, R - 4), (0, 100, 6))], \
        [poly((T, H), (i - 3, H, RI), (i - 3, M0, RI), (T, M0)), poly((T, M1), (i, M1, RI), (i, 100 - H, RI), (T, 100 - H))], W


def A():
    i, bar = W - T, 57
    return [poly((0, 100), (0, 0, R), (W, 0, R), (W, 100), (i, 100), (i, bar + H), (T, bar + H), (T, 100))], \
        [poly((T, bar), (T, H, RI), (i, H, RI), (i, bar))], W


def S():
    i = W - T
    return [poly((0, 0, R - 2), (W - 2, 0), (W - 2, H), (T, H, 9), (T, M0, 9), (W, M0, R - 4), (W, 100, R - 2), (2, 100),
                 (2, 100 - H), (i, 100 - H, 9), (i, M1, 9), (0, M1, R - 4))], [], W


def E():
    w = 82
    return [poly((0, 0, R), (w, 0), (w, H), (T, H, RI), (T, M0), (w - 7, M0), (w - 7, M1), (T, M1), (T, 100 - H, RI),
                 (w, 100 - H), (w, 100), (0, 100, R))], [], w


def F():
    w = 80
    return [poly((0, 0, R), (w, 0), (w, H), (T, H, RI), (T, M0), (w - 7, M0), (w - 7, M1), (T, M1), (T, 100), (0, 100))], [], w


def O():
    return [poly((0, 0, R), (W, 0, R), (W, 100, R), (0, 100, R))], \
        [poly((T, H, RI), (W - T, H, RI), (W - T, 100 - H, RI), (T, 100 - H, RI))], W


def C():
    w = 84
    return [poly((0, 0, R), (w, 0), (w, H), (T, H, RI), (T, 100 - H, RI), (w, 100 - H), (w, 100), (0, 100, R))], [], w


LINE = [(B, 0), (A, 11), (S, 11), (E, 11), (O, 34), (F, 12), (A, 34), (C, 11), (E, 11)]

COLUMN, ROW = 34, 35       # Distances between the screen's parts, and their size.
PART = 27, 28


def screen(lit, dark):
    body = ""
    for digit, column, on, off in zip((0xA, 0xC, 0xE), range(3), lit, dark):
        for row in range(4):
            x, y = column * COLUMN, row * ROW
            shape = poly((x, y, 5), (x + PART[0], y, 5), (x + PART[0], y + PART[1], 5), (x, y + PART[1], 5))
            body += path([shape], on if digit >> (3 - row) & 1 else off)
    return body, 2 * COLUMN + PART[0], 3 * ROW + PART[1]


def build(theme):
    ink, lit, dark = THEMES[theme]
    body, width, height = screen(lit, dark)
    outers, holes, _ = set_line(LINE, SLANT)
    dx, dy = width + 30, (height - 100) / 2
    body += path(place(outers + holes, lambda x, y: (x + dx, y + dy)), ink, fill_rule="evenodd")
    return (0, 0, dx + bounds(outers)[2], height), body
