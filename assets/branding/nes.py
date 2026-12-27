"""US NES costume: fat red letters in a red racetrack outline, over a line of wide squared caps.

This is the logo on the console and its boxes. The red letters have thick upright
strokes, thin level ones and slots for counters. The caps are black, or white on dark.
"""
from logokit import bounds, corner, ellipse, path, place, poly, set_line

THEMES = {
    # letters and outline, caps
    "light": ("#ff0000", "#000000"),
    "dark": ("#ff2020", "#ffffff"),
}

# ---- the red letters --------------------------------------------------------

T, H = 31, 14              # stem of a capital, its level strokes
X, LOW = 30, 103.5         # top and bottom of the round small letters
MID = (X + LOW) / 2


def slot(x0, x1, y0, y1, r=17):
    """A narrow upright counter with round ends."""
    m = (x0 + x1) / 2
    return [(x0, y0 + r), corner(x0, y0 + r, x0, y0, m, y0), corner(m, y0, x1, y0, x1, y0 + r), (x1, y1 - r),
            corner(x1, y1 - r, x1, y1, m, y1), corner(m, y1, x0, y1, x0, y1 - r)]


def B():
    w, i = 92, 60
    return [poly((0, 0), (w - 4, 0, 25), (w - 4, 47, 20), (w - 26, 48.5), (w, 50, 23), (w, 100, 26), (0, 100))], \
        [poly((T, H), (i - 3, H, 13), (i - 3, 43, 13), (T, 43)),
         poly((T, 55), (i, 55, 14), (i, 100 - H, 14), (T, 100 - H))], w


def a():
    return [[(5, 54), corner(5, 54, 5, X, 41, X), corner(41, X, 81, X, 81, 60), (81, 100), (51, 100), (51, 95),
             (45, 101, 37, LOW, 28, LOW), corner(28, LOW, 0, LOW, 0, 81), (0, 65, 14, 59, 51, 57), (51, 49),
             corner(51, 49, 51, 37.5, 42, 37.5), corner(42, 37.5, 32, 37.5, 32, 48), (32, 54)]], \
        [[(51, 65), (36, 67, 29, 70, 29, 80), corner(29, 80, 29, 94, 39, 94), corner(39, 94, 51, 94, 51, 83)]], 81


def s():
    w = 74
    half = [(w / 2, X), (57, X, 71, 36, 71, 50), (47, 50), (47, 42, 44, 37.5, 37, 37.5), (30, 37.5, 26, 41, 26, 46),
            (26, 56, w, 52, w, 81), (w, 95, 58, LOW, w / 2, LOW)]
    turned = place([half], lambda x, y: (w - x, 2 * MID - y))[0]
    return [half + turned[1:]], [], w


def e():
    w, i, j = 88, 32, 57
    m = (i + j) / 2
    return [[(w, 67), (i, 67), (i, 79), corner(i, 79, i, 95, m, 95), corner(m, 95, j, 95, j, 79), (j, 76.5),
             (w - 2, 76.5), (81, 93, 64, LOW, w / 2, LOW), corner(w / 2, LOW, 0, LOW, 0, MID),
             corner(0, MID, 0, X, w / 2, X), corner(w / 2, X, w, X, w, 67)]], \
        [[(i, 56.5), (i, 53), corner(i, 53, i, 37.5, m, 37.5), corner(m, 37.5, j, 37.5, j, 53), (j, 56.5)]], w


def o():
    w = 88
    return [ellipse(w / 2, MID, w / 2, LOW - MID)], [slot(31.5, 56.5, 38, 95.5)], w


def f():
    t0, t1 = 16, 46
    return [[(0, 23.5), (t0, 23.5), corner(t0, 23.5, t0, -2, 52, -2), (60, -2, 66, -1, 71, 0), (71, 11),
             (56, 7, t1, 9, t1, 19), (t1, 23.5), (64, 23.5), (64, 33.5), (t1, 33.5), (t1, 100), (t0, 100), (t0, 33.5),
             (0, 33.5)]], [], 64


def A():
    w, top, leg, m0, m1 = 112, 38, 34, 65, 77
    k = (w - top) / 200                    # run of a side for each unit of height
    y = 100 - (w - 2 * leg) / (2 * k)      # where the inner sides would meet
    inner = lambda h: leg + k * (100 - h)
    return [[(0, 100), ((w - top) / 2, 0), ((w + top) / 2, 0), (w, 100), (w - leg, 100), (w - inner(m1), m1),
             (inner(m1), m1), (leg, 100)]], [[(w / 2, y), (w - inner(m0), m0), (inner(m0), m0)]], w


def C():
    w, i, j, c = 102, 34, 68, 52
    m = (i + j) / 2
    return [[(w - 2, 37), (j, 37), (j, 26), corner(j, 26, j, 7, m, 7), corner(m, 7, i, 7, i, 30), (i, 70),
             corner(i, 70, i, 93, m, 93), corner(m, 93, j, 93, j, 74), (j, 63), (w, 63), (w - 2, 88, 79, 102, c, 102),
             corner(c, 102, 0, 102, 0, 50), corner(0, 50, 0, -2, c, -2), (79, -2, w - 4, 12, w - 2, 37)]], [], w


def E():
    return [[(0, 0), (78, 0), (78, H), (T, H), (T, 42), (71, 42), (71, 55), (T, 55), (T, 100 - H), (80, 100 - H),
             (80, 100), (0, 100)]], [], 80


# ---- the squared caps -------------------------------------------------------

CT, CH = 32, 25            # stem and bar weight
W = 124
IN = W - CT                # where the right stem starts
R, RI = 31, 7              # outer and inner corner radii
M0, M1 = 41, 59            # middle bar


def cap_A():
    return [poly((0, 100), (0, 0, R), (W, 0, R), (W, 100), (IN, 100), (IN, 75), (CT, 75), (CT, 100))], \
        [poly((CT, 50), (CT, CH, RI), (IN, CH, RI), (IN, 50))], W


def cap_B():
    return [poly((0, 0), (W, 0, 27), (W, 45, 15), (W - 12, 49), (W, 53, 15), (W, 100, 27), (0, 100))], \
        [poly((CT, y, RI), (IN, y, RI), (IN, y + 17, RI), (CT, y + 17, RI)) for y in (22, 61)], W


def cap_C():
    return [poly((0, 0, R), (112, 0), (112, CH), (CT, CH, RI), (CT, 100 - CH, RI), (112, 100 - CH), (112, 100),
                 (0, 100, R))], [], 112


def cap_D():
    return [poly((0, 0), (W, 0, R), (W, 100, R), (0, 100))], \
        [poly((CT, CH), (IN, CH, RI), (IN, 100 - CH, RI), (CT, 100 - CH))], W


def cap_E():
    return [poly((0, 0), (112, 0), (112, CH), (29, CH, 7.9), (29, M0, 7.9), (108, M0), (108, M1), (29, M1, 7.9),
                 (29, 100 - CH, 7.9), (112, 100 - CH), (112, 100), (0, 100, R))], [], 112


def cap_I():
    return [[(0, 0), (CT, 0), (CT, 100), (0, 100)]], [], CT


def cap_N():
    return [poly((0, 0), (W, 0, R), (W, 100), (IN, 100), (IN, CH, RI), (CT, CH, RI), (CT, 100), (0, 100))], [], W


def cap_O():
    return [poly((0, 0, R), (W, 0, R), (W, 100, R), (0, 100, R))], \
        [poly((CT, CH, RI), (IN, CH, RI), (IN, 100 - CH, RI), (CT, 100 - CH, RI))], W


def cap_R():
    return [poly((0, 0), (W, 0, 28), (W, 56, 24), (W - 12, 60), (W - 2, 66, 9), (W - 2, 100), (IN - 2, 100),
                 (IN - 2, 74, RI), (CT, 74, RI), (CT, 100), (0, 100))], \
        [poly((CT, 23, RI), (IN, 23, RI), (IN, 49, RI), (CT, 49, RI))], W


def cap_T():
    m, s = 60, CT / 2
    return [poly((0, 0), (120, 0), (120, CH), (m + s, CH, RI), (m + s, 100), (m - s, 100), (m - s, CH, RI),
                 (0, CH))], [], 120


def cap_U():
    return [poly((0, 0), (CT, 0), (CT, 100 - CH, RI), (IN, 100 - CH, RI), (IN, 0), (W, 0), (W, 100, R),
                 (0, 100, R))], [], W


def cap_X():
    m, leg, c = 63, 43, 24
    return [[(0, 0), (leg, 0), (m, 29), (126 - leg, 0), (126, 0), (m + c + 5, 50), (126, 100), (126 - leg, 100),
             (m, 71), (leg, 100), (0, 100), (m - c - 5, 50)]], [], 126


def cap_Y():
    m, s = W / 2, 17
    return [poly((0, 0), (CT, 0), (CT, 45, RI), (IN, 45, RI), (IN, 0), (W, 0), (W, 70, R), (m + s, 70), (m + s, 100),
                 (m - s, 100), (m - s, 70), (0, 70, R))], [], W


CAPS = {"A": cap_A, "B": cap_B, "C": cap_C, "D": cap_D, "E": cap_E, "I": cap_I, "N": cap_N, "O": cap_O, "R": cap_R,
        "T": cap_T, "U": cap_U, "X": cap_X, "Y": cap_Y}

# ---- the logo ---------------------------------------------------------------

LINE = [(B, 0), (a, 11), (s, 11), (e, 11), (o, 42), (f, 8), (A, 40), (C, 7), (E, 15)]
TAGLINE = "ARBITRARY CODE EXECUTION"
TRACK, SPACE = 18, 78        # between caps, between their words
OUTLINE, SIDE, RISE = 26, 84, 56   # outline weight; from its outer edge to the letters, across and up
OVERHANG = 1.06              # width of the caps line against the outline
GAP = 25                     # between the two


def racetrack(x0, y0, x1, y1):
    """A box with round ends, a little longer than half circles."""
    m, r = (y0 + y1) / 2, (y1 - y0) / 2 * 1.04
    return [(x0 + r, y0), (x1 - r, y0), corner(x1 - r, y0, x1, y0, x1, m), corner(x1, m, x1, y1, x1 - r, y1),
            (x0 + r, y1), corner(x0 + r, y1, x0, y1, x0, m), corner(x0, m, x0, y0, x0 + r, y0)]


def caps_line(text):
    items = [(CAPS[ch], SPACE if before == " " else TRACK) for before, ch in zip(" " + text, text) if ch != " "]
    return set_line(items)


def build(theme):
    red, ink = THEMES[theme]
    outers, holes, _ = set_line(LINE)
    x0, _, x1, _ = bounds(outers)
    left, right, top, bottom = x0 - SIDE, x1 + SIDE, -RISE, 100 + RISE
    ring = [racetrack(left + q, top + q, right - q, bottom - q) for q in (0, OUTLINE)]
    body = path(ring + outers + holes, red, fill_rule="evenodd")
    caps, cap_holes, _ = caps_line(TAGLINE)
    c0, _, c1, _ = bounds(caps)
    width = (right - left) * OVERHANG
    k, x, y = width / (c1 - c0), (left + right - width) / 2, bottom + GAP
    body += path(place(caps + cap_holes, lambda px, py: (x + (px - c0) * k, y + py * k)), ink, fill_rule="evenodd")
    return (x, top, width, y + 100 * k - top), body
