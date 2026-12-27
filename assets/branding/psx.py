"""1990s disc console costume: a red letter standing on a lying one in yellow, green and blue, beside a wordmark.

The standing letter is an A and the one it stands on a B: A on its base. The
lettering is mixed case with squarish bowls, thin bars and strokes that stop
short of the stem.
"""
from logokit import bounds, corner, ellipse, path, place, set_line

T, H = 15.6, 10            # stem and bar weight
X = 23.5                   # top of the small letters
Q = .64                    # bowls are squarer than ellipses

THEMES = {
    # word, standing letter, lying letter from left to right
    "light": ("#231f20", "#df0024", "#f3c300", "#00a99d", "#2f6db5"),
    "dark": ("#f4f4f6", "#ee1c36", "#f8cb12", "#08b5a8", "#3d80cf"),
}


def curve(start, *turns):
    """Bowl through quarter turns, each (corner x, corner y, end x, end y)."""
    out = [start]
    for cx, cy, x, y in turns:
        out.append(corner(*out[-1][-2:], cx, cy, x, y, Q))
    return out


def B():
    bowl = curve((38, 0), (62, 0, 62, 25), (62, 45, 51, 48.5), (66, 52, 66, 73), (66, 100, 40, 100))
    upper = curve((33, H), (46.5, H, 46.5, 26), (46.5, 43.5, 35, 43.5))
    lower = curve((36, 53.5), (50, 53.5, 50, 72), (50, 100 - H, 36, 100 - H))
    return [[(0, 0), *bowl, (0, 100)]], [[(T, H), *upper, (25, 43.5), (25, 53.5), *lower, (T, 100 - H)]], 66


def a():
    i = 61 - T
    return [[(10, X + .5), *curve((37, X), (61, X, 61, 48)), (61, 99.5),
             *curve((34, 100), (0, 100, 0, 76), (0, 53, 25, 53)), (35.5, 53), (35.5, 61.5),
             *curve((30, 61.5), (T, 61.5, T, 76), (T, 90.5, 34, 90.5)), (i, 90),
             *curve((i, 48), (i, X + H, 31, X + H)), (10, X + H + .5)]], [], 61


def S(w=46, top=X):
    y = lambda t: top + t * (100 - top) / 100
    i = w - T
    return [[(w - 5, top + .5), *curve((w * .53, top), (0, top, 0, y(29)), (0, y(54), w * .34, y(55))),
             *curve((w * .57, y(56.5)), (i, y(57.5), i, y(73)), (i, 100 - H, w * .47, 100 - H)), (3, 99.5 - H),
             (3, 99.5), *curve((w * .5, 100), (w, 100, w, y(70)), (w, y(43.5), w * .65, y(42))),
             *curve((w * .44, y(40.5)), (T, y(39.5), T, y(25)), (T, top + H, w * .54, top + H)),
             (w - 5, top + H + .5)]], [], w


def e():
    w, m = 62, 31
    return [[(w, 67), *curve((w, 59), (w, X - .5, m, X - .5), (0, X - .5, 0, 61.5), (0, 100.5, 34, 100.5)),
             (56, 99.5), (56, 99.5 - H), *curve((37, 100.5 - H), (T, 100.5 - H, T, 67))]], \
        [[*curve((T, 57.5), (T, X + H, m, X + H), (w - T, X + H, w - T, 57.5))]], w


def o():
    w, mid, half = 67, (X + 100) / 2, (101 - X) / 2
    return [ellipse(w / 2, mid, w / 2, half, Q)], [ellipse(w / 2, mid, w / 2 - T - 1, half - H, Q)], w


def f():
    return [[(0, 100), *curve((0, 20), (0, 0, 20, 0)), (35, .5), (35, H), *curve((26, H), (T, H, T, 20)),
             (T, X), (33, X), (33, X + H), (T, X + H), (T, 100)]], [], 33


def A():
    w, leg, k = 83, 17, .335   # k: run of a leg for a rise of 1
    at = lambda y: (100 - y) * k
    y0, y1 = 64, 64 + H
    apex = 100 - (w / 2 - leg) / k
    return [[(0, 100), (at(0), 0), (w - at(0), 0), (w, 100), (w - leg, 100), (w - leg - at(y1), y1),
             (leg + at(y1), y1), (leg, 100)]], \
        [[(w / 2, apex), (w - leg - at(y0), y0), (leg + at(y0), y0)]], w


def C():
    w = 61
    return [[(w, .5), *curve((40, 0), (0, 0, 0, 50), (0, 100, 40, 100)), (w, 99.5), (w, 99.5 - H),
             *curve((43, 100 - H), (T + .5, 100 - H, T + .5, 50), (T + .5, H, 43, H)), (w, H + .5)]], [], w


def E():
    w = 51
    return [[(0, 0), (w, 0), (w, H), (T, H), (T, 43.5), (w - 4, 43.5), (w - 4, 53.5), (T, 53.5), (T, 100 - H),
             (w, 100 - H), (w, 100), (0, 100)]], [], w


LINE = [(B, 0), (a, 11), (S, 12), (e, 11), (o, 31), (f, 13), (A, 20), (C, 6), (E, 15)]

# ---- the symbol -------------------------------------------------------------
# Drawn flat, then put in place: right and down on the floor, along the wall and up.

RIGHT, DOWN = (.944, -.33), (.953, .303)
LONG, DEEP = 700, 400      # the lying letter
WALL = 262                 # where on it the other one stands
BAR, SLOT = 94, 59         # its three strokes and the gaps between them
GREEN, BLUE = 195, 440     # where the colours change
SYMBOL, GUTTER = 192, 34   # height, distance to the word


def floor(x, y):
    return x * RIGHT[0] + y * DOWN[0], x * RIGHT[1] + y * DOWN[1]


def wall(x, z):
    px, py = floor(WALL, x)
    return px, py - z


def lying():
    """B in three colours; the green lies under both neighbours, to leave no seam."""
    stem, r = 120, SLOT / 2
    tops = [i * (BAR + SLOT) for i in range(3)]
    yellow = [(0, 0), (GREEN, 0), (GREEN, BAR), (stem, BAR), (stem, tops[1]), (GREEN, tops[1]),
              (GREEN, tops[1] + BAR), (stem, tops[1] + BAR), (stem, tops[2]), (GREEN, tops[2]), (GREEN, DEEP), (0, DEEP)]
    green = [[(GREEN - 5, y), (BLUE + 5, y), (BLUE + 5, y + BAR), (GREEN - 5, y + BAR)] for y in tops]
    mid, end = DEEP / 2, LONG - 120
    blue = [(BLUE, 0), *curve((LONG - 190, 0), (LONG - 15, 0, LONG - 15, 105), (LONG - 15, 170, LONG - 60, mid),
                              (LONG, mid + 30, LONG, mid + 95), (LONG, DEEP, LONG - 190, DEEP)), (BLUE, DEEP)]
    for y in (tops[2], tops[1]):
        blue += [(BLUE, y), *curve((end - 40, y), (end, y, end, y - r), (end, y - SLOT, end - 40, y - SLOT)),
                 (BLUE, y - SLOT)]
    return [yellow], green, [blue]


def standing():
    stem, slot, top = 150, 61, 650
    foot, r = stem + slot, slot / 2
    outer = [(0, 0), (0, top), *curve((190, top), (DEEP, top, DEEP, 390)), (DEEP, 0), (foot, 0), (foot, 185),
             (stem, 185), (stem, 0)]
    slit = [(stem, 285), *curve((stem, 530), (stem, 530 + r, stem + r, 530 + r), (foot, 530 + r, foot, 530)),
            (foot, 285)]
    return [outer, slit]


def build(theme):
    ink, red, *floors = THEMES[theme]
    shapes = [place(part, floor) for part in lying()] + [place(standing(), wall)]
    x0, y0, x1, y1 = bounds(sum(shapes, []))
    k = SYMBOL / (y1 - y0)
    top = 50 - SYMBOL / 2
    put = lambda part: place(part, lambda x, y: ((x - x0) * k, top + (y - y0) * k))
    yellow, green, blue, upright = map(put, shapes)
    body = path(green, floors[1]) + path(yellow, floors[0]) + path(blue, floors[2])
    body += path(upright, red, fill_rule="evenodd")
    outers, holes, _ = set_line(LINE)
    dx = (x1 - x0) * k + GUTTER
    body += path(place(outers + holes, lambda x, y: (x + dx, y)), ink, fill_rule="evenodd")
    return (0, top, dx + bounds(outers)[2], SYMBOL), body
