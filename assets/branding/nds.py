"""Nintendo DS costume: a small wide line whose O is the upper screen, then ACE at double height.

The grey lower screen hangs under the O. The small caps have one weight. The big
ones are heavy, with thick upright strokes and thin level ones.
"""
from logokit import corner, path, place, poly, set_line

THEMES = {
    # letters and upper screen, lower screen
    "light": ("#231f20", "#929497"),
    "dark": ("#f1f1f2", "#8b8d91"),
}

# ---- the small line ---------------------------------------------------------

T, H = 17, 15.5                      # stem and bar weight
M0, M1 = 50 - H / 2, 50 + H / 2      # middle bar


def B():
    w, up = 98, 93
    outer = [(0, 0), (up - 26, 0), corner(up - 26, 0, up, 0, up, 25), (up, 37, up - 4, 44, up - 12, 49),
             (w - 4, 53, w, 61, w, 73), corner(w, 73, w, 100, w - 28, 100), (0, 100)]

    def counter(y0, y1, right):
        r = (y1 - y0) / 2
        return [(T, y0), (right - r, y0), corner(right - r, y0, right, y0, right, y0 + r),
                corner(right, y0 + r, right, y1, right - r, y1), (T, y1)]
    return [outer], [counter(H, M0, up - T), counter(M1, 100 - H, w - T)], w


def A():
    return slanted(118, 49, 69, 20, 20, 62, 77)


def S():
    w = 98
    i, q = w - T, M1 / 2 - .3
    r = q - H
    return [poly((w - 5, H), (T, H, r), (T, M0, r), (w, M0, q), (w, 100, q), (3, 100), (3, 100 - H), (i, 100 - H, r),
                 (i, M1, r), (0, M1, q), (0, 0, q), (w - 5, 0))], [], w


def E():
    return [[(0, 0), (90, 0), (90, H), (T, H), (T, M0), (86, M0), (86, M1), (T, M1), (T, 100 - H), (91, 100 - H),
             (91, 100), (0, 100)]], [], 91


def F():
    return [[(0, 0), (86, 0), (86, H), (T, H), (T, M0 + 1), (80, M0 + 1), (80, M1 + 1), (T, M1 + 1), (T, 100),
             (0, 100)]], [], 86


def slanted(w, a0, a1, left, right, bar0, bar1):
    """An A: its width, both ends of its flat top, the width of its feet, and its bar."""
    lo = lambda y: left + a0 * (100 - y) / 100
    ro = lambda y: w - right - (w - a1) * (100 - y) / 100
    t = (w - left - right) / (a0 + w - a1)
    top = 100 - 100 * t
    return [[(0, 100), (a0, 0), (a1, 0), (w, 100), (w - right, 100), (ro(bar1), bar1), (lo(bar1), bar1), (left, 100)]], \
        [[(lo(top), top), (ro(bar0), bar0), (lo(bar0), bar0)]], w


# ---- the big word -----------------------------------------------------------


def big_A():
    return slanted(132, 49, 83, 25, 35, 63.5, 77)


def big_C():
    w = 113
    return [[(w, 4), (98, .5, 85, -1, 71, -1), (28, -1, 0, 18, 0, 50), (0, 82, 28, 101, 71, 101),
             (85, 101, 98, 99.5, w, 96), (w, 79), (100, 84.5, 90, 87, 78, 87), (50, 87, 34, 74, 34, 50),
             (34, 26, 50, 13, 78, 13), (90, 13, 100, 15.5, w, 21)]], [], w


def big_E():
    return [[(0, 0), (86, 0), (86, 15), (33, 15), (33, 42), (81, 42), (81, 57), (33, 57), (33, 85), (88, 85),
             (88, 100), (0, 100)]], [], 88


# ---- the logo ---------------------------------------------------------------

SMALL = .472                         # size of the small line
SCREEN_W, SCREEN_H = 60, 100 * SMALL
FRAME, R, RI = 8.2, 9, 1.6           # its weight, outer and inner corner radii
BELOW = 100 - 2 * SCREEN_H           # between the screens


def screen(x, y):
    box = lambda i, r: poly((x + i, y + i, r), (x + SCREEN_W - i, y + i, r), (x + SCREEN_W - i, y + SCREEN_H - i, r),
                            (x + i, y + SCREEN_H - i, r))
    return [box(0, R), box(FRAME, RI)]


def build(theme):
    ink, grey = THEMES[theme]
    letters = []

    def add(line, x, scale):
        outers, holes, width = set_line(line)
        letters.extend(place(outers + holes, lambda px, py: (x + px * scale, py * scale)))
        return x + width * scale

    x = add([(B, 0), (A, 13), (S, 14), (E, 25)], 0, SMALL) + 25
    upper, lower = screen(x, 0), screen(x, SCREEN_H + BELOW)
    x = add([(F, 0)], x + SCREEN_W + 11, SMALL)
    x = add([(big_A, 0), (big_C, 1), (big_E, 10)], x - 8, 1)   # the A leans in under the F
    body = path(lower, grey, fill_rule="evenodd") + path(letters + upper, ink, fill_rule="evenodd")
    return (0, -1, x, 102), body
