"""US Super NES costume: tall condensed oblique caps in red, small caps reversed out of a bar, grey stripe field."""
import math

from logokit import bounds, path, place, poly, set_line

SLANT = math.tan(math.radians(10))
T, H = 12.5, 11.5          # stem and bar weight
R, RI = 15, 3.5            # outer and inner corner radii
W = 38
M0, M1 = 44.5, 56          # middle bar

THEMES = {
    # letters and bar, bar text, stripes
    "light": ("#fc0c18", "#ffffff", "#929096"),
    "dark": ("#ff1f2b", "#ffffff", "#8b8a90"),
}


def B():
    outer = poly((0, 0), (W - 1, 0, R), (W - 1, 45, 5), (W - 5, 50), (W, 55, 5), (W, 100, R), (0, 100))
    return [outer], [poly((T, H), (W - T - 1, H, RI), (W - T - 1, M0, RI), (T, M0)),
                     poly((T, M1), (W - T, M1, RI), (W - T, 100 - H, RI), (T, 100 - H))], W


def A():
    w, a, leg = 43, 14.5, 12.8
    k = a / 100
    y = 100 - (w - 2 * leg) / (2 * k)
    outer = poly((0, 100), (a, 0), (w - a, 0), (w, 100), (w - leg, 100), (w - leg - k * 22, 78),
                 (leg + k * 22, 78), (leg, 100))
    return [outer], [poly((w / 2, y), (w - leg - k * 33, 67), (leg + k * 33, 67))], w


def S():
    i = W - T
    return [poly((W, 36), (i, 36), (i, H, RI), (T, H, RI + 1), (T, 27, 14), (W, 62, 14), (W, 100, R), (0, 100, R),
                 (0, 64), (T, 64), (T, 100 - H, RI), (i, 100 - H, RI + 1), (i, 73, 14), (0, 38, 14), (0, 0, R),
                 (W, 0, R))], [], W


def E(bottom=32):
    out = [(0, 0), (33, 0), (33, H), (T, H), (T, M0), (29, M0), (29, M1), (T, M1)]
    out += [(T, 100 - H), (bottom, 100 - H), (bottom, 100)] if bottom else [(T, 100)]
    return [out + [(0, 100)]], [], bottom or 33


def F():
    return E(bottom=None)


def O():
    return [poly((0, 100, R), (0, 0, R), (W, 0, R), (W, 100, R))], \
        [poly((T, 100 - H, RI), (T, H, RI), (W - T, H, RI), (W - T, 100 - H, RI))], W


def C():
    i = W - T
    return [poly((W, 36), (i, 36), (i, H, RI), (T, H, RI), (T, 100 - H, RI), (i, 100 - H, RI), (i, 64), (W, 64),
                 (W, 100, R), (0, 100, R), (0, 0, R), (W, 0, R))], [], W


# ---- bar text: rounder, relatively wider and heavier small caps, set wide -----

ST, SH, SW = 17, 15.5, 57    # stem, bar, letter width
SR, SI = 24, 9               # outer and inner corner radii


def small_A():
    w, a, leg = 66, 23.5, 18
    k = a / 100
    y = 100 - (w - 2 * leg) / (2 * k)
    return [[(0, 100), (a, 0), (w - a, 0), (w, 100), (w - leg, 100), (w - leg - k * 23, 77), (leg + k * 23, 77),
             (leg, 100)]], [[(w / 2, y), (w - leg - k * 37, 63), (leg + k * 37, 63)]], w


def small_B():
    i = SW - ST
    return [poly((0, 0), (SW - 2, 0, 22), (SW - 2, 45, 9), (SW - 7, 49), (SW, 54, 9), (SW, 100, SR), (0, 100))], \
        [poly((ST, SH), (i - 2, SH, SI), (i - 2, 42, SI), (ST, 42)),
         poly((ST, 57), (i, 57, SI), (i, 100 - SH, SI), (ST, 100 - SH))], SW


def small_R():
    i = SW - ST
    return [poly((0, 0), (SW, 0, SR), (SW, 49, 12), (SW - 7, 54), (SW - 1, 60, 8), (SW - 1, 100), (i - 1, 100),
                 (i - 1, 62, 5), (ST, 62), (ST, 100), (0, 100))], \
        [poly((ST, SH), (i, SH, SI), (i, 47, SI), (ST, 47))], SW


def small_C():
    i = SW - ST
    return [poly((SW, 35), (i, 35), (i, SH, SI), (ST, SH, SI), (ST, 100 - SH, SI), (i, 100 - SH, SI), (i, 65),
                 (SW, 65), (SW, 100, SR), (0, 100, SR), (0, 0, SR), (SW, 0, SR))], [], SW


def small_D():
    i = SW - ST
    return [poly((0, 0), (SW, 0, SR), (SW, 100, SR), (0, 100))], \
        [poly((ST, SH), (i, SH, SI), (i, 100 - SH, SI), (ST, 100 - SH))], SW


def small_O():
    i = SW - ST
    return [poly((0, 100, SR), (0, 0, SR), (SW, 0, SR), (SW, 100, SR))], \
        [poly((ST, 100 - SH, SI), (ST, SH, SI), (i, SH, SI), (i, 100 - SH, SI))], SW


def small_U():
    i = SW - ST
    return [poly((0, 0), (ST, 0), (ST, 100 - SH, SI), (i, 100 - SH, SI), (i, 0), (SW, 0), (SW, 100, SR),
                 (0, 100, SR))], [], SW


def small_E():
    w, a, b = 50, 42, 57
    return [[(0, 0), (w, 0), (w, SH), (ST, SH), (ST, a), (w - 5, a), (w - 5, b), (ST, b), (ST, 100 - SH),
             (w, 100 - SH), (w, 100), (0, 100)]], [], w


def small_I():
    return [[(0, 0), (ST, 0), (ST, 100), (0, 100)]], [], ST


def small_T():
    w = 54
    a, b = (w - ST) / 2, (w + ST) / 2
    return [[(0, 0), (w, 0), (w, SH), (b, SH), (b, 100), (a, 100), (a, SH), (0, SH)]], [], w


def small_Y():
    w, leg = 64, 19.5
    a, b, m = (w - ST) / 2, (w + ST) / 2, w / 2
    return [[(0, 0), (leg, 0), (m, 41), (w - leg, 0), (w, 0), (b, 61), (b, 100), (a, 100), (a, 61)]], [], w


def small_X():
    w, leg, c = 64, 20, 10.5
    m = w / 2
    return [[(0, 0), (leg, 0), (m, 34), (w - leg, 0), (w, 0), (m + c, 50), (w, 100), (w - leg, 100), (m, 66),
             (leg, 100), (0, 100), (m - c, 50)]], [], w


def small_N():
    w, leg = 60, 17
    return [[(0, 0), (19, 0), (w - leg, 62), (w - leg, 0), (w, 0), (w, 100), (w - 19, 100), (leg, 38), (leg, 100),
             (0, 100)]], [], w


SMALL = {"A": small_A, "B": small_B, "C": small_C, "D": small_D, "E": small_E, "I": small_I, "N": small_N,
         "O": small_O, "R": small_R, "T": small_T, "U": small_U, "X": small_X, "Y": small_Y}
KERN = {"RA": -7, "AR": -7, "TR": -4, "RY": -7, "EX": -5, "XE": -5, "BI": 3, "UT": -4, "IO": 2}   # optical


def small_line(text, width, space=85):
    """Set text at cap height 100, tracked out so that it is exactly this wide."""
    def items(track):
        out, gap, prev = [], 0, ""
        for ch in text:
            if ch == " ":
                gap += space
                prev = ""
                continue
            out.append((SMALL[ch], gap + (KERN.get(prev + ch, 0))))
            gap, prev = track, ch
        return out
    measure = lambda t: (lambda b: b[2] - b[0])(bounds(set_line(items(t), SLANT)[0]))
    w0 = measure(0)
    return set_line(items((width - w0) / (measure(1) - w0)), SLANT)


# ---- the logo ---------------------------------------------------------------

LINE = [(B, 0), (A, 4), (S, 5), (E, 7), (O, 30), (F, 7), (A, 30), (C, 5), (E, 7)]
TAGLINE = "ARBITRARY CODE EXECUTION"
BAR_TOP, BOTTOM = 106, 135   # the bar under the word
SCAP, SPAD = 20.5, 8         # bar text: cap height, side padding
FIELD, GUTTER = 138, 14      # stripe field to the left, as on the US box
DIGITS = (0xA, 0xC, 0xE)     # what the stripes say
PER, LEAN = 3, .26           # stripes per button, slant between frames
THIN, THICK = .22, .78       # of the distance between stripes


def stripes(left):
    """The avatar's mark, woven into the stripes: 0xACE as three frames, left to right,
    of four buttons, highest bit on top. Stripes are thick where a button is pressed."""
    n = 4 * PER
    pitch = BOTTOM / (n - 1 + THICK)

    def edge(frame, y):
        lean = LEAN * (BOTTOM / 2 - y) if 0 < frame < len(DIGITS) else 0
        return left + frame * FIELD / len(DIGITS) + lean

    out = []
    for i in range(n):
        mid = (i + THICK / 2) * pitch
        for f, digit in enumerate(DIGITS):
            half = pitch * (THICK if digit >> (3 - i // PER) & 1 else THIN) / 2
            y0, y1 = mid - half, mid + half
            out.append([(edge(f, y0), y0), (edge(f + 1, y0), y0), (edge(f + 1, y1), y1), (edge(f, y1), y1)])
    return out


def build(theme):
    red, white, grey = THEMES[theme]
    outers, holes, _ = set_line(LINE, SLANT)
    x0, _, x1, _ = bounds(outers)
    bar = lambda a, b, y0, y1: [(a, y0), (b, y0), (b, y1), (a, y1)]
    left = x0 - GUTTER - FIELD
    body = path(stripes(left), grey)
    body += path(outers + holes, red, fill_rule="evenodd")
    body += path([bar(x0, x1, BAR_TOP, BOTTOM)], red)
    k = SCAP / 100
    small, small_holes, _ = small_line(TAGLINE, (x1 - x0 - 2 * SPAD) / k)
    dx, dy = x0 + SPAD - bounds(small)[0] * k, (BAR_TOP + BOTTOM - SCAP) / 2
    body += path(place(small + small_holes, lambda x, y: (dx + x * k, dy + y * k)), white, fill_rule="evenodd")
    return (left, 0, x1 - left, BOTTOM), body
