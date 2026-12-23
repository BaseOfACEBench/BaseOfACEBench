"""Original Game Boy costume: medium-weight slanted humanist caps printed on grey casing.

The 1989 hardware wordmark is much lighter than the later bold one the GBA
inherited, so these are separate letters. The plate borrows the console's one
large bottom-right corner; the twin stripes echo the ones on its screen bezel.
"""
import math

from logokit import corner, ellipse, path, poly, ribbon, set_line, bounds

SLANT = math.tan(math.radians(9))
STEM, BAR = 15.5, 14.5

THEMES = {
    # letters, plate, stripes
    "light": ("#393c9f", None, ("#a3285f", "#393c9f")),
    "dark": ("#34379c", "#cbc7c2", ("#a3285f", "#34379c")),
}


def B():
    up, lo, waist = 52, 59, 48
    outer = [(0, 0), (up - 24, 0), corner(up - 24, 0, up, 0, up, 23), (up, 35, up - 6, 43, up - 14, waist - 1),
             (lo - 7, waist + 3, lo, 60, lo, 73), corner(lo, 73, lo, 100, lo - 28, 100), (0, 100)]

    def counter(y0, y1, right):
        r = (y1 - y0) / 2
        return [(STEM, y0), (right - r, y0), corner(right - r, y0, right, y0, right, y0 + r),
                corner(right, y0 + r, right, y1, right - r, y1), (STEM, y1)]
    return [outer], [counter(BAR, 42, 36.5), counter(55.5, 100 - BAR, 43)], lo


def A():
    w, a0, a1, foot, bar0, bar1 = 77, 29, 46, 16, 59, 72.5
    left = lambda x, y: x + a0 * (100 - y) / 100
    right = lambda x, y: x - (w - a1) * (100 - y) / 100
    t = (w - 2 * foot) / (a0 + w - a1)
    outer = [(0, 100), (a0, 0), (a1, 0), (w, 100), (w - foot, 100), (right(w - foot, bar1), bar1),
             (left(foot, bar1), bar1), (foot, 100)]
    counter = [(foot + a0 * t, 100 - 100 * t), (right(w - foot, bar0), bar0), (left(foot, bar0), bar0)]
    return [outer], [counter], w


def S():
    spine = [(46, 9.5), (41, 7.5, 36, 6.8, 31, 6.8), (17, 6.8, 9, 14.5, 9, 26), (9, 39, 18, 44, 27, 49.5),
             (36, 55, 45, 60, 45, 74), (45, 86, 36, 93.2, 22, 93.2), (15, 93.2, 8, 92, 1.5, 89.5)]
    return [ribbon(spine, 7.4)], [], 53


def E(bottom=50):
    top, mid, m0, m1 = 49, 44, 42.5, 57
    out = [(0, 0), (top, 0), (top, BAR), (STEM, BAR), (STEM, m0), (mid, m0), (mid, m1), (STEM, m1)]
    out += [(STEM, 100 - BAR), (bottom, 100 - BAR), (bottom, 100)] if bottom else [(STEM, 100)]
    return [out + [(0, 100)]], [], bottom or top


def F():
    return E(bottom=None)


def O():
    return [ellipse(40, 50, 40, 51, .56)], [ellipse(40, 50, 24.5, 36.5, .56)], 80


def C():
    # Open bowl with upright cut ends.
    spine = [(63, 11), (56, 8, 50, 6.8, 44, 6.8), (22, 6.8, 7.7, 25, 7.7, 50),
             (7.7, 75, 22, 93.2, 44, 93.2), (50, 93.2, 56, 92, 63, 89)]
    return [ribbon(spine, 7.4)], [], 64


LINE = [(B, 0), (A, 3), (S, 5), (E, 10), (O, 34), (F, 10), (A, 30), (C, 5), (E, 9)]


def build(theme):
    ink, plate, stripes = THEMES[theme]
    outers, holes, _ = set_line(LINE, SLANT)
    x0, y0, x1, y1 = bounds(outers)
    pad, gap, thick = (24, 12, 5.5) if plate else (0, 13, 5.5)
    x0, x1 = x0 - pad, x1 + pad
    body = ""
    top = y0 - gap - 2.6 * thick
    if plate:
        box = (x0, top - 11, x1 - x0, y1 + 14 - top + 11)
        a, b, c, e = box[0], box[1], box[0] + box[2], box[1] + box[3]
        body += path([poly((a, b + 14), (a, b, 11), (c, b, 11), (c, e, 44), (a, e, 11))], plate)
    else:
        box = (x0, top, x1 - x0, y1 - top)
    for i, color in enumerate(stripes):
        y = top + i * 1.6 * thick
        body += path([[(x0 + pad, y), (x1 - pad, y), (x1 - pad, y + thick), (x0 + pad, y + thick)]], color)
    body += path(outers + holes, ink, fill_rule="evenodd")
    return box, body
