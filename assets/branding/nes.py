"""US NES costume: heavy squared caps in red on a controller face, between its grey bars.

The lettering is upright and round-cornered, to stay apart from the slanted,
condensed red of the Super NES. The D-pad and the two buttons are generic shapes.
"""
from logokit import bounds, ellipse, path, poly, set_line

T, H = 22, 18              # stem and bar weight
W = 71                     # body width
R, RI = 27, 9              # outer and inner corner radii
M0, M1 = 41, 59            # middle bar

THEMES = {
    # letters and buttons, casing, face, pressed and idle bars, cross
    "light": ("#ec1c26", "#c4c1bc", "#17171a", "#8f8d93", "#5a595f", "#303036"),
    "dark": ("#f5222d", "#cfccc6", "#17171a", "#8f8d93", "#5a595f", "#303036"),
}


def B():
    i = W - T
    return [poly((0, 0), (W - 2, 0, 24), (W - 2, 44, 10), (W - 8, 49.5), (W, 55, 10), (W, 100, 25), (0, 100))], \
        [poly((T, H), (i - 2, H, RI), (i - 2, M0, RI), (T, M0)),
         poly((T, M1), (i, M1, RI), (i, 100 - H, RI), (T, 100 - H))], W


def A():
    w, a, leg = 84, 29, 23.5
    k = a / 100
    y = 100 - (w - 2 * leg) / (2 * k)
    return [[(0, 100), (a, 0), (w - a, 0), (w, 100), (w - leg, 100), (w - leg - k * 18, 82), (leg + k * 18, 82),
             (leg, 100)]], [[(w / 2, y), (w - leg - k * 35, 65), (leg + k * 35, 65)]], w


def S():
    i, r = W - T, 26
    return [poly((W, 32), (i, 32), (i, H, RI), (T, H, RI), (T, M0, RI), (W, M0, r), (W, 100, r), (0, 100, r),
                 (0, 68), (T, 68), (T, 100 - H, RI), (i, 100 - H, RI), (i, M1, RI), (0, M1, r), (0, 0, r),
                 (W, 0, r))], [], W


def E(bottom=66):
    top, mid = 64, 59
    out = [(0, 0), (top, 0), (top, H), (T, H), (T, M0), (mid, M0), (mid, M1), (T, M1)]
    out += [(T, 100 - H), (bottom, 100 - H), (bottom, 100)] if bottom else [(T, 100)]
    return [out + [(0, 100)]], [], bottom or top


def F():
    return E(bottom=None)


def O():
    w = W + 3
    return [poly((0, 100, R), (0, 0, R), (w, 0, R), (w, 100, R))], \
        [poly((T, 100 - H, RI), (T, H, RI), (w - T, H, RI), (w - T, 100 - H, RI))], w


def C():
    i = W - T
    return [poly((W, 35), (i, 35), (i, H, RI), (T, H, RI), (T, 100 - H, RI), (i, 100 - H, RI), (i, 65), (W, 65),
                 (W, 100, R), (0, 100, R), (0, 0, R), (W, 0, R))], [], W


# ---- the logo ---------------------------------------------------------------

LINE = [(B, 0), (A, 2), (S, 3), (E, 9), (O, 32), (F, 9), (A, 27), (C, 3), (E, 9)]
DIGITS = (0xA, 0xC, 0xE)     # what the bars say
BARS = (-46, -27, 115, 134)  # their tops: two above the word, two below
THICK, THIN = 12, 3          # a pressed and an idle button
RIM, PAD = 12, 13            # casing around the face, face around the bars
GUTTER = 22                  # between the word and what stands beside it
ARM = 23                     # half the width of the cross's arms
REACH = 58                   # from its centre to the end of an arm
WELL, CAP, NEXT = 88, 35, 98  # button well, button radius, distance between buttons


def box(x0, y0, x1, y1, r=0):
    return poly((x0, y0, r), (x1, y0, r), (x1, y1, r), (x0, y1, r))


def cross(cx, cy, reach, arm, r):
    """A plus sign with rounded ends."""
    p, a = reach, arm
    corners = [(-a, -p, r), (a, -p, r), (a, -a), (p, -a, r), (p, a, r), (a, a), (a, p, r), (-a, p, r), (-a, a),
               (-p, a, r), (-p, -a, r), (-a, -a)]
    return poly(*((cx + x, cy + y, *rest) for x, y, *rest in corners))


def bars(x0, x1):
    """The avatar's mark in the grey bars: 0xACE as three frames, left to right,
    of four buttons, highest bit on top. A bar is thick where a button is pressed."""
    pressed, idle, step = [], [], (x1 - x0) / len(DIGITS)
    for row, y in enumerate(BARS):
        mid = y + THICK / 2
        idle.append(box(x0, mid - THIN / 2, x1, mid + THIN / 2))
        on = [digit >> (3 - row) & 1 for digit in DIGITS]
        start = None
        for f, bit in enumerate(on + [0]):   # held frames join into one bar
            if bit and start is None:
                start = f
            elif not bit and start is not None:
                pressed.append(box(x0 + start * step, y, x0 + f * step, y + THICK, 3))
                start = None
    return pressed, idle


def build(theme):
    red, casing, face, grey, dim, dark = THEMES[theme]
    outers, holes, _ = set_line(LINE)
    x0, _, x1, _ = bounds(outers)
    pad = x0 - GUTTER - REACH - 5
    first = x1 + GUTTER + WELL / 2
    left, right = pad - REACH - 5 - PAD - RIM, first + NEXT + WELL / 2 + PAD + RIM
    top, bottom = BARS[0] - PAD - RIM, BARS[-1] + THICK + PAD + RIM
    body = path([box(left, top, right, bottom, 14)], casing)
    body += path([box(left + RIM, top + RIM, right - RIM, bottom - RIM, 9)], face)
    pressed, idle = bars(x0, x1)
    body += path(idle, dim) + path(pressed, grey)
    body += path([cross(pad, 50, REACH + 5, ARM + 5, 8)], casing) + path([cross(pad, 50, REACH, ARM, 4)], dark)
    buttons = (first, first + NEXT)
    body += path([box(x - WELL / 2, 50 - WELL / 2, x + WELL / 2, 50 + WELL / 2, 9) for x in buttons], casing)
    body += path([ellipse(x, 50, CAP, CAP) for x in buttons], red)
    body += path(outers + holes, red, fill_rule="evenodd")
    return (left, top, right - left, bottom - top), body
