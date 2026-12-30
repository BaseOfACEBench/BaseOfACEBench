"""PC Engine CD-ROM² costume: the PC Engine's logo, over CD-ROM² in the wide, square letters that the drive has on its lid."""
from shapely.affinity import scale, translate
from shapely.geometry import Point, box
from shapely.ops import unary_union

import pce
from logokit import line, path, rings

W, H, T, R = 66, 44, 13, 15            # a letter, its weight, and how round it is
MIDDLE, TOP = 352, 27                  # below the middle of the ring

# Glyphs are shapely shapes between y = 0 and H, and their width.


def C():
    t, w, h = T / 2, W, H - T / 2
    return line(T, (w, t), (t, t, R), (t, h, R), (w, h)), W


def D():
    t, w, h = T / 2, W - T / 2, H - T / 2
    return line(T, (t, t), (w, t, R), (w, h, R), (t, h), closed=True), W


def dot():
    return Point(7, H / 2).buffer(7, 32), 14


def rom_R():
    t, w, h = T / 2, W - T / 2, 25
    return unary_union([box(0, 0, T, H), line(T, (t, t), (w, t, 8.5), (w, h, 8.5), (t, h), closed=True), box(W - T, h + 5, W, H)]), W


def O():
    t, w, h = T / 2, W - T / 2, H - T / 2
    return line(T, (t, t, R), (w, t, R), (w, h, R), (t, h, R), closed=True), W


def M():
    t, w = T / 2, 74 - T / 2
    return unary_union([line(T, (t, H), (t, t, R), (w, t, R), (w, H)), box(37 - t, t, 37 + t, H)]), 74


def two():
    """A small one, up high."""
    form = line(12, (2, 6), (42, 6, 8.5), (42, 24, 8.5), (6, 24, 8.5), (6, 42), (48, 42))
    return translate(scale(form, .5, .5, origin=(0, 0)), 0, -8), 24


def build(theme):
    (x0, y0, width, height), body = pce.build(theme)
    out, x = [], 0
    for glyph, gap in ((C, 0), (D, 8), (dot, 7), (rom_R, 7), (O, 8), (M, 8), (two, 6)):
        form, advance = glyph()
        x += gap
        out.append(translate(form, x))
        x += advance
    below = translate(unary_union(out), MIDDLE - x / 2, TOP)
    return (x0, y0, width, TOP + H - y0), body + path(rings(below), pce.RED[theme], fill_rule="evenodd")
