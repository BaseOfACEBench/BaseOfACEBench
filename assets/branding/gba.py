"""Game Boy Advance costume: slanted humanist caps, a smaller wide techno word, one thick contour.

shapely is only used to measure the outline (tight viewBox, enclosed gaps).
"""
import math

from shapely.geometry import MultiPolygon, Polygon
from shapely.ops import unary_union

from logokit import corner, d, ellipse, flatten, num, ribbon

# ---- style parameters -------------------------------------------------------
SLANT = math.tan(math.radians(9))  # big word only; the small word is upright
STEM, BAR = 21.0, 21.0             # big word stroke weights
SMALL = 70.0                       # small word cap height, centred on the big word
SSTEM, SBAR = 20.0, 16.0           # small word stroke weights
SRAD, SQUARE = 19.0, 0.74          # small word corner radius and squareness
BORDER = 17.5                      # contour width around everything
MITER = 4

THEMES = {
    # name: (letters, contour, keyline or None)
    "light": ("#ffffff", "#1f00cc", None),
    "dark": ("#ffffff", "#3a1cff", None),
}

# ---- big word: heavy humanist caps, drawn upright and then slanted -----------
# Each returns (outer contours, counters, advance width).


def big_B():
    up, lo, waist, r1, r2 = 66, 75, 49, 24.5, 26.5
    outer = [(0, 0), (up - 25, 0), corner(up - 25, 0, up, 0, up, r1), 
             (up, r1 + 11, up - 5, waist - 5, up - 13, waist - 1),
             (lo - 6, waist + 2, lo, waist + 12, lo, 100 - r2),
             corner(lo, 100 - r2, lo, 100, lo - 27, 100), (0, 100)]
    def counter(y0, y1, right):
        r = (y1 - y0) / 2
        return [(STEM, y0), (right - r, y0), corner(right - r, y0, right, y0, right, y0 + r, .6),
                corner(right, y0 + r, right, y1, right - r, y1, .6), (STEM, y1)]
    return [outer], [counter(BAR, 39.5, 45), counter(60, 100 - BAR, 53)], lo


def big_A():
    w, a0, a1, foot, bar0, bar1 = 84, 28, 53, 22, 51, 70
    l = lambda x, y: x + a0 * (100 - y) / 100               # left leg edges
    r = lambda x, y: x - (w - a1) * (100 - y) / 100         # right leg edges
    outer = [(0, 100), (a0, 0), (a1, 0), (w, 100), (w - foot, 100), (r(w - foot, bar1), bar1),
             (l(foot, bar1), bar1), (foot, 100)]
    t = (w - 2 * foot) / (a0 + w - a1)                      # where the inner edges meet
    counter = [(foot + a0 * t, 100 - 100 * t), (r(w - foot, bar0), bar0), (l(foot, bar0), bar0)]
    return [outer], [counter], w


def big_S():
    h = STEM / 2 - .2
    spine = [(53, 11.5), (47, 10, 41, 9.5, 35, 9.5), (20, 9.5, 11.5, 15.5, 11.5, 27),
             (11.5, 40.5, 22, 45, 31, 49.5), (40, 54, 49.5, 58.5, 49.5, 72),
             (49.5, 84, 40, 90.5, 25, 90.5), (18, 90.5, 11, 90, 4, 88.5)]
    return [ribbon(spine, h)], [], 60


def big_E(top=57, mid=52, bottom=60):
    m0, m1 = 39.5, 60.5
    out = [(0, 0), (top, 0), (top, BAR), (STEM, BAR), (STEM, m0), (mid, m0), (mid, m1), (STEM, m1)]
    out += [(STEM, 100 - BAR), (bottom, 100 - BAR), (bottom, 100)] if bottom else [(STEM, 100)]
    return [out + [(0, 100)]], [], bottom or top


def big_F():
    return big_E(top=57, mid=51, bottom=None)


def big_O():
    return [ellipse(41, 50, 41, 51, .56)], [ellipse(41, 50, 20.5, 31.5, .56)], 82


# ---- small word: wide squared caps, upright, one cut per letter --------------


def small_A():
    h, w, flat, run, leg = SMALL, 101, 18, 41.5, 22.5
    # Open A: the crossbar drops to the baseline as a foot on the left leg.
    k = run / h
    ix = run + flat / 2 - .5                 # inner apex and end of the foot
    iy = (ix + leg - w) / -k                 # height where the right leg's inner edge hits ix
    iy = h - iy
    return [[(0, h), (run, 0), (run + flat, 0), (w, h), (w - leg, h), (ix, iy),
             (ix - (h - SBAR - iy) * k, h - SBAR), (ix, h - SBAR), (ix, h)]], [], w


def small_C():
    h, w, r, cut = SMALL, 80, SRAD, 26.5
    c = lambda *a: corner(*a, SQUARE)
    return [[(r, 0), (w - r, 0), c(w - r, 0, w, 0, w, r), (w, cut), (w - SSTEM, cut), (w - SSTEM, SBAR),
             (SSTEM, SBAR), (SSTEM, h - SBAR), (w - SSTEM, h - SBAR), (w - SSTEM, h - cut), (w, h - cut),
             (w, h - r), c(w, h - r, w, h, w - r, h), (r, h), c(r, h, 0, h, 0, h - r), (0, r),
             c(0, r, 0, 0, r, 0)]], [], w


def small_E():
    h, w = SMALL, 75
    a, b = (h - SBAR) / 2, (h + SBAR) / 2
    return [[(0, 0), (w, 0), (w, SBAR), (SSTEM, SBAR), (SSTEM, a), (w - 22, a), (w - 22, b), (SSTEM, b),
             (SSTEM, h - SBAR), (w, h - SBAR), (w, h), (0, h)]], [], w


BIG = {"A": big_A, "B": big_B, "E": big_E, "F": big_F, "O": big_O, "S": big_S}
TECH = {"A": small_A, "C": small_C, "E": small_E}

# (glyph, set, gap to the previous glyph's advance edge); negative gaps tuck.
LOGO = [("B", BIG, 0), ("A", BIG, 0), ("S", BIG, 1), ("E", BIG, 4),
        ("O", BIG, 24), ("F", BIG, 5), ("A", TECH, 26), ("C", TECH, 5), ("E", TECH, 7)]


def layout(items):
    outers, holes, x = [], [], 0.0
    for name, face, gap in items:
        o, c, adv = face[name]()
        x += gap
        if face is BIG:
            f = lambda px, py, x=x: (x + px + SLANT * (100 - py), py)
        else:
            f = lambda px, py, x=x: (x + px, py + (100 - SMALL) / 2)
        move = lambda ct: [tuple(v for i in range(0, len(s), 2) for v in f(s[i], s[i + 1])) for s in ct]
        outers += map(move, o)
        holes += map(move, c)
        x += adv
    return outers, holes


# ---- output -----------------------------------------------------------------


def seams(items):
    """Backing between letters where the contour should run straight."""
    last = None
    out, x, prev, top, bot = [], 0.0, None, (100 - SMALL) / 2, (100 + SMALL) / 2
    for name, face, gap in items:
        adv = face[name]()[2]
        x += gap
        if face is TECH:
            if prev:
                y = bot - SBAR if prev[0] == "A" else top   # an A only fills its foot line
                out.append([(prev[1], y), (x + adv / 2, y), (x + adv / 2, bot), (prev[1], bot)])
            prev = (name, x + adv - SSTEM)
        elif (last, name) == ("S", "E"):  # hide the S overshoot
            out.append([(px + SLANT * (100 - py), py) for px, py in
                        [(x - 10, 0), (x, 0), (x, 100), (x - 10, 100)]])
        last = name
        x += adv
    if prev:  # close the open side of the last letter
        out.append([(x - SSTEM, top), (x, top), (x, bot), (x - SSTEM, bot)])
    return out


def build(theme):
    fill, edge, key = THEMES[theme]
    outers, holes = layout(LOGO)
    backing = outers + seams(LOGO)
    shape = unary_union([Polygon(flatten(c)).buffer(BORDER, join_style="mitre", mitre_limit=MITER)
                         for c in backing])
    assert not isinstance(shape, MultiPolygon), "contour is in pieces: tighten the spacing"
    # Any gap the contour does not quite close is filled, as a solid backing.
    plugs = [[*p.exterior.coords][:-1] for p in
             (Polygon(r).buffer(1) for r in shape.interiors)]
    grow = key[1] if key else 0
    x0, y0, x1, y1 = shape.buffer(grow, join_style="mitre", mitre_limit=MITER).bounds
    box = (x0, y0, x1 - x0, y1 - y0)
    back = d(backing)
    stroke = lambda color, w: (f'<path fill="{color}" stroke="{color}" stroke-width="{num(2 * w)}" '
                               f'stroke-linejoin="miter" stroke-miterlimit="{MITER}" d="{back}"/>\n')
    body = stroke(key[0], BORDER + grow) if key else ""
    body += stroke(edge, BORDER)
    if plugs:
        body += f'<path fill="{edge}" d="{d(plugs)}"/>\n'
    body += f'<path fill="{fill}" fill-rule="nonzero" d="{d(outers)}"/>\n'
    if holes:
        body += f'<path fill="{edge}" d="{d(holes)}"/>\n'
    return box, body
