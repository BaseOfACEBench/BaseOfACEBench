"""Game Boy Color costume: a heavy slanted BASE, then five round letters in the five case colors.

OF ACE has as many letters as the console's last word, so each gets one color. The
round letters are thick strokes with round ends, each a little turned and out of line.
"""
import math

from gba import SLANT, big_A, big_B, big_E, big_S
from logokit import bounds, d, num, path, place, set_line

STROKE = 25.0

THEMES = {
    # BASE, then O F A C E: berry, grape, kiwi, dandelion, teal
    "light": ("#2a2486", ("#d9145f", "#6a35b5", "#6fae0a", "#f0a800", "#0097ab")),
    "dark": ("#f4f3fa", ("#f0246e", "#8f56e0", "#8fd01c", "#ffc61a", "#12b8cc")),
}

BASE = [(big_B, 0), (big_A, 0), (big_S, 1), (big_E, 4)]

# Center lines of the round letters, as open or closed strokes, and the width between them.
H = STROKE / 2
TOP, BOTTOM = H, 100 - H


def O():
    r, m = 31, 50
    k = .56
    return [[(0, m), (0, m - 37.5 * k, r - r * k, TOP, r, TOP), (r + r * k, TOP, 2 * r, m - 37.5 * k, 2 * r, m),
             (2 * r, m + 37.5 * k, r + r * k, BOTTOM, r, BOTTOM), (r - r * k, BOTTOM, 0, m + 37.5 * k, 0, m)]], 2 * r


def F():
    return [[(42, TOP), (0, TOP), (0, BOTTOM)], [(0, 51), (34, 51)]], 42


def A():
    return [[(0, BOTTOM), (35, TOP), (70, BOTTOM)], [(12, 71), (58, 71)]], 70


def C():
    return [[(56, 27), (50, 17, 42, TOP, 32, TOP), (12, TOP, 0, 28, 0, 50), (0, 72, 12, BOTTOM, 32, BOTTOM),
             (42, BOTTOM, 50, 83, 56, 73)]], 56


def E():
    return [[(43, TOP), (0, TOP), (0, BOTTOM), (45, BOTTOM)], [(0, 50), (36, 50)]], 45


# (letter, gap before it, degrees clockwise, how far down)
ROUND = [(O, 36, -5, 0), (F, 14, 4, -3), (A, 26, -4, 1), (C, 12, 5, -2), (E, 18, -5, 1)]


def build(theme):
    ink, colors = THEMES[theme]
    outers, holes, x = set_line(BASE, SLANT)
    body = path(outers + holes, ink, fill_rule="evenodd")
    x0, y0, x1, y1 = bounds(outers)
    for (glyph, gap, turn, down), color in zip(ROUND, colors):
        lines, width = glyph()
        x += gap + H
        c, s = math.cos(math.radians(turn)), math.sin(math.radians(turn))
        mid = width / 2

        def f(px, py, x=x):
            px, py = px - mid, py - 50
            return x + mid + px * c - py * s, 50 + down + px * s + py * c
        lines = place(lines, f)
        a, b, e, g = bounds(lines)
        x0, y0, x1, y1 = min(x0, a - H), min(y0, b - H), max(x1, e + H), max(y1, g + H)
        # d() closes every contour, and only the O is a closed one.
        shape = d(lines) if glyph is O else d(lines).replace("Z", "")
        body += (f'<path fill="none" stroke="{color}" stroke-width="{num(STROKE)}" stroke-linecap="round" '
                 f'stroke-linejoin="round" d="{shape}"/>\n')
        x += width + H
    return (x0, y0, x1 - x0, y1 - y0), body
