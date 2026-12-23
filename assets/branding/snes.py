"""US Super NES costume: tall condensed oblique caps in red over a solid bar, grey stripe field."""
import math

from logokit import bounds, d, path, poly, set_line, spade

SLANT = math.tan(math.radians(10))
T, H = 12.5, 11.5          # stem and bar weight
R, RI = 15, 3.5            # outer and inner corner radii
W = 38
M0, M1 = 44.5, 56          # middle bar

THEMES = {
    # letters and bar, stripes
    "light": ("#fc0c18", "#929096"),
    "dark": ("#ff1f2b", "#8b8a90"),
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


LINE = [(B, 0), (A, 4), (S, 5), (E, 7), (O, 30), (F, 7), (A, 30), (C, 5), (E, 7)]
BAR_TOP, BOTTOM = 107, 124   # the solid bar under the word
STRIPES, DUTY = 13, 0.55     # stripe field to the left, as on the US box


def build(theme):
    red, grey = THEMES[theme]
    outers, holes, _ = set_line(LINE, SLANT)
    x0, _, x1, _ = bounds(outers)
    bar = lambda a, b, y0, y1: [(a, y0), (b, y0), (b, y1), (a, y1)]
    left, right, pitch = x0 - 14 - 112, x0 - 14, BOTTOM / (STRIPES - 1 + DUTY)
    # The spade is cut out of the stripes, so it takes the background's colour.
    cut = d([bar(left, right, 0, BOTTOM), spade((left + right) / 2, BOTTOM / 2, 102, lean=.26)])
    body = f'<defs><clipPath id="cut"><path clip-rule="evenodd" d="{cut}"/></clipPath></defs>\n'
    body += path([bar(left, right, i * pitch, (i + DUTY) * pitch) for i in range(STRIPES)], grey, clip_path="url(#cut)")
    body += path(outers + holes, red, fill_rule="evenodd")
    body += path([bar(x0, x1, BAR_TOP, BOTTOM)], red)
    return (left, 0, x1 - left, BOTTOM), body
