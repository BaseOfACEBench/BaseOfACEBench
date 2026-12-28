"""WonderSwan costume: a red swirl with an A for its eye, beside a wide slanted line with clipped corners.

The swirl looks the same upside down, and each half ends in a wing. The letters are flat and heavy, with
one weight, and each has a corner cut off where a pen would start or stop.
"""
import math

from logokit import bounds, corner, ellipse, path, place, poly, set_line

SLANT = math.tan(math.radians(14))
T, H = 21, 17.5            # stem and bar weight
X = 27                     # top of the small letters
CUT, R = 13, 11            # clipped and round corners

THEMES = {
    # letters, swirl
    "light": ("#17171a", "#d7061f"),
    "dark": ("#f5f5f7", "#f0142f"),
}

# ---- the letters ------------------------------------------------------------


def B():
    w = 84
    return [poly((CUT, 0), (w - 5, 0, R + 4), (w - 5, 45), (w - 10, 50.5), (w, 60), (w, 100, R + 6), (0, 100), (0, CUT))], \
        [poly((T, H), (w - 5 - T, H, 4), (w - 5 - T, 42, 4), (T, 42)),
         poly((T, 42 + H), (w - T, 42 + H, 5), (w - T, 100 - H, 5), (T, 100 - H))], w


def a():
    w, m = 72, 56
    return [poly((6, X), (w, X, R + 4), (w, 100), (CUT, 100), (0, 100 - CUT), (0, m, R), (w - T, m), (w - T, X + H, 4),
                 (0, X + H))], \
        [poly((T, m + 14, 3), (w - T, m + 14), (w - T, 100 - 14), (T, 100 - 14, 3))], w


def s():
    w, m = 68, (X + 100) / 2
    b = 15.5
    return [poly((w, X), (w - 6, X + b + 1), (T, X + b + 1, 3), (T, m - b / 2, 3), (w, m - b / 2, R), (w, 100, R + 3), (0, 100),
                 (6, 99 - b), (w - T, 99 - b, 3), (w - T, m + b / 2, 3), (0, m + b / 2, R), (0, X + CUT), (CUT, X))], [], w


def e():
    w, m = 73, 70
    return [poly((CUT, X), (w, X, R + 4), (w, m), (T, m), (T, 100 - H, 4), (w - 2, 100 - H), (w - 9, 100), (0, 100, R + 3),
                 (0, X + CUT))], \
        [poly((T, X + 15), (w - T, X + 15, 4), (w - T, m - 13), (T, m - 13))], w


def o():
    w = 76
    return [poly((CUT, X), (w, X, R + 4), (w, 100 - CUT), (w - CUT, 100), (0, 100, R + 4), (0, X + CUT))], \
        [poly((T, X + H, 3), (w - T, X + H, 5), (w - T, 100 - H, 3), (T, 100 - H, 5))], w


def f():
    w = 54
    return [poly((0, 0, R + 4), (w, 0), (w - 6, H), (T, H, 4), (T, X + 3), (w - 7, X + 3), (w - 11, X + 3 + 15), (T, X + 18),
                 (T, 100), (0, 100))], [], w


def A():
    w = 88
    return [poly((CUT + 12, 0), (w, 0, R + 6), (w, 100), (w - T, 100), (w - T, 72), (T, 72), (T, 100), (0, 100), (0, CUT + 12))], \
        [poly((T, 72 - 16), (w - T, 72 - 16), (w - T, H, 5), (T + 9, H), (T, H + 9))], w


def C():
    w = 80
    return [poly((CUT + 6, 0), (w, 0), (w - 6, H), (T + 5, H), (T, H + 5), (T, 100 - H, 5), (w - 3, 100 - H), (w - 11, 100),
                 (0, 100, R + 6), (0, CUT + 6))], [], w


def E():
    w, m = 78, 50
    return [poly((CUT, 0), (w, 0), (w - 6, H), (T, H), (T, m - 8), (w - 9, m - 8), (w - 14, m + 8), (T, m + 8), (T, 100 - H, 4),
                 (w - 3, 100 - H), (w - 11, 100), (0, 100, R + 3), (0, CUT))], [], w


BASE_OF = [(B, 0), (a, 9), (s, 9), (e, 9), (o, 27), (f, 10)]
ACE = [(A, 34), (C, 10), (E, 10)]

# ---- the swirl --------------------------------------------------------------
# Around (0, 0), 200 high or so. Half of its outline, from the left rim over the top to the right one.

HALF = [(-98, -34), (-98, -78, -66, -100, -22, -100), (42, -100, 98, -58, 122, -6), (100, -34, 72, -48, 38, -47),
        (76, -25, 98, 4, 98, 34)]
TILT = math.radians(33)
SWIRL, GUTTER = 164, 26    # height, distance to the letters


def turned(points):
    return [tuple(-v for v in p) for p in points]


def tilted(x, y):
    return x * math.cos(TILT) - y * math.sin(TILT), x * math.sin(TILT) + y * math.cos(TILT)


def eye():
    """An A in the hole, which stands on its rim. It slants like the letters."""
    return poly((-41, 41), (-8, -41), (17, -41), (36, 41), (13, 41), (9, 24), (-11, 24), (-18, 41)), \
        poly((-5, 9), (6, 9), (2, -16))


def swirl():
    outline = [HALF[0], *HALF[1:], *turned(HALF)[1:]]
    hole = place([ellipse(0, 0, 74, 53)], tilted)[0]
    return [outline, hole], list(eye())


def emblem(color):
    """The swirl at its size and place, and the width it takes."""
    ring, letter = swirl()
    x0, y0, x1, y1 = bounds(ring)
    k = SWIRL / (y1 - y0)
    put = lambda part: place(part, lambda x, y: ((x - x0) * k, 50 + (y - (y0 + y1) / 2) * k))
    return path(put(ring), color, fill_rule="evenodd") + path(put(letter), color, fill_rule="evenodd"), (x1 - x0) * k


def build(theme):
    ink, red = THEMES[theme]
    body, width = emblem(red)
    outers, holes, _ = set_line(BASE_OF + ACE, SLANT)
    dx = width + GUTTER
    body += path(place(outers + holes, lambda x, y: (x + dx, y)), ink, fill_rule="evenodd")
    return (0, 50 - SWIRL / 2, dx + bounds(outers)[2], SWIRL), body
