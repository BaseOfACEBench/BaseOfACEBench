"""US Genesis costume: wide chamfered blade letters in blue-black, set in a chrome badge with a tab."""
from logokit import bounds, num, path, place, set_line, spade

T, H = 33, 22            # stem and bar weight
W = 98                    # body width
RISE = 66                  # tab height above the plate
C1, C2 = 30, 18            # chamfer, on the 30 degree diagonal that every cut shares
M0, M1 = 38.5, 60          # middle bar


def slope(y):
    """Horizontal run of the shared diagonal for a rise of y."""
    return y * C1 / C2


def B():
    i = W - 30
    return [[(0, 0), (W - 3, 0), (W - 3, 38), (W - 14, 48), (W, 55), (W, 100 - C2), (W - C1, 100), (0, 100)]], \
        [[(T, H), (i - 3, H), (i - 3, M0), (T, M0)], [(T, M1), (i, M1), (i, 100 - H), (T, 100 - H)]], W


def A():
    c, i, foot = 45, W - T, 58
    low = c + 5                       # the counter's diagonal, parallel to the shoulder
    return [[(0, 100), (0, c), (slope(c), 0), (W, 0), (W, 100), (i, 100), (i, 78), (T, 78), (T, 100)]], \
        [[(T, foot), (T, low), (i, low - (i - T) * C2 / C1), (i, foot)]], W


def S():
    i = W - T
    return [[(0, C2), (C1, 0), (W + 12, 0), (W + 12 - slope(H), H), (T, H), (T, M0), (W, M0), (W, 100 - C2),
             (W - C1, 100), (-10, 100), (-10 + slope(H), 100 - H), (i, 100 - H), (i, M1), (0, M1)]], [], W


def E(bottom=True):
    top, mid = 110, 92
    out = [(0, 100), (0, C2), (C1, 0), (top, 0), (top - slope(H), H), (T, H), (T, M0), (mid, M0),
           (mid - slope(M1 - M0), M1), (T, M1)]
    out += [(T, 100 - H), (top + 1, 100 - H), (top + 1 - slope(H), 100)] if bottom else [(T, 100)]
    return [out], [], top


def F():
    return E(bottom=False)


def O():
    i = W - T
    return [[(0, 100), (0, C2), (C1, 0), (W, 0), (W, 100 - C2), (W - C1, 100)]], \
        [[(T, H), (i, H), (i, 100 - H), (T, 100 - H)]], W


def C():
    top = 107
    return [[(0, 100), (0, C2), (C1, 0), (top, 0), (top - slope(H), H), (T, H), (T, 100 - H), (top, 100 - H),
             (top - slope(H), 100)]], [], top


LINE = [(B, 0), (A, 13), (S, 23), (E, 15), (O, 44), (F, 14), (A, 36), (C, 14), (E, 8)]


def grad(name, stops, x1, y1, x2, y2, extra=""):
    s = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in stops)
    return (f'<linearGradient id="{name}" gradientUnits="userSpaceOnUse" x1="{num(x1)}" y1="{num(y1)}" '
            f'x2="{num(x2)}" y2="{num(y2)}"{extra}>{s}</linearGradient>')


def badge(x0, x1, y0, y1, inset=0.0):
    """Octagonal plate with a trapezoid tab, optionally inset by a rim width."""
    q, cx = inset, (x0 + x1) / 2
    t1, t0, rise = 98, 62, RISE      # tab half widths at the foot and at the top
    a, b = 56, 33                   # corner cuts
    s = .58 * q
    return [(x0 + q, y0 + b + s), (x0 + a + .3 * q, y0 + q), (cx - t1 + .55 * q, y0 + q), (cx - t0 + .55 * q, y0 - rise + q),
            (cx + t0 - .55 * q, y0 - rise + q), (cx + t1 - .55 * q, y0 + q), (x1 - a - .3 * q, y0 + q), (x1 - q, y0 + b + s),
            (x1 - q, y1 - b - s), (x1 - a - .3 * q, y1 - q), (x0 + a + .3 * q, y1 - q), (x0 + q, y1 - b - s)]


STREAKS = {
    "light": [(0, "#03041a"), (.35, "#071559"), (.75, "#0c2a94"), (1, "#2c55c4")],
    "dark": [(0, "#040826"), (.35, "#091a68"), (.75, "#0e2f9e"), (1, "#2a54c8")],
}


def build(theme):
    outers, holes, _ = set_line(LINE)
    lx0, _, lx1, _ = bounds(outers)
    x0, x1, y0, y1 = lx0 - 40, lx1 + 40, -30, 131
    top = y0 - RISE
    dx, dy = 30, 30 * C1 / C2       # streaks run along the shared diagonal
    defs = "<defs>" + grad("rim", [(0, "#ffffff"), (.35, "#c9cbe0"), (.55, "#8587a8"), (.75, "#eceef8"), (1, "#7a7c9c")],
                           0, top, 0, y1)
    defs += grad("plate", [(0, "#a9b6d2"), (.55, "#ccd0e2"), (1, "#f3f2f4")], 0, top, 0, y1)
    defs += grad("face", STREAKS[theme],
                 0, 0, dx, dy, ' spreadMethod="reflect"')
    defs += "</defs>\n"
    body = defs
    body += path([badge(x0, x1, y0, y1)], "url(#rim)")
    body += path([badge(x0, x1, y0, y1, 7)], "#4d5074")
    body += path([badge(x0, x1, y0, y1, 9.5)], "url(#plate)")
    glyphs = outers + holes
    line = dict(fill_rule="evenodd", stroke_linejoin="miter", stroke_miterlimit=3)
    body += path(place(glyphs, lambda x, y: (x + 1.5, y + 3)), "#23264a", stroke="#23264a", stroke_width=8, **line)
    body += path(glyphs, "#ffffff", stroke="#ffffff", stroke_width=7, **line)
    body += path(glyphs, "url(#face)", fill_rule="evenodd")
    pip = [spade((x0 + x1) / 2, top + 44, 54)]
    body += path(pip, "#ffffff", stroke="#ffffff", stroke_width=8, stroke_linejoin="round")
    body += path(pip, "#0a1c8c")
    return (x0, top, x1 - x0, y1 - top), body
