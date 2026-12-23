#!/usr/bin/env python3
"""Generate the "BASE OF ACE" logo family (handheld-advance style).

    nix shell --impure --expr 'with import <nixpkgs> {}; [ resvg (python3.withPackages (p: [ p.shapely ])) ]' \\
        -c python3 build_logo.py

All lettering is original and drawn here from parameters: no font is used.
Units: cap height of the big word = 100, y points down, baseline at y = 100.
shapely is only used to measure the outline (tight viewBox, enclosed gaps).
"""
import argparse
import math
import subprocess
from pathlib import Path

from shapely.geometry import LineString, MultiPolygon, Polygon
from shapely.ops import unary_union

HERE = Path(__file__).resolve().parent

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
PANEL = "#121218"
STRIP_W, STRIP_H, LOGO_W = 480, 130, 416

K = 0.5523

# ---- path helpers -----------------------------------------------------------
# A contour is [(x, y), seg, seg, ...]; seg is (x, y) or (x1, y1, x2, y2, x, y).


def corner(x0, y0, cx, cy, x1, y1, k=K):
    """Quarter curve from (x0, y0) to (x1, y1) around the corner (cx, cy)."""
    return (x0 + (cx - x0) * k, y0 + (cy - y0) * k,
            x1 + (cx - x1) * k, y1 + (cy - y1) * k, x1, y1)


def ellipse(cx, cy, rx, ry, k=K):
    p = [(cx, cy - ry), (cx + rx, cy), (cx, cy + ry), (cx - rx, cy)]
    c = [(cx + rx, cy - ry), (cx + rx, cy + ry), (cx - rx, cy + ry), (cx - rx, cy - ry)]
    return [p[0]] + [corner(*p[i], *c[i], *p[(i + 1) % 4], k) for i in range(4)]


def bez(p0, s, t):
    u = 1 - t
    return tuple(u**3 * p0[i] + 3*u*u*t * s[i] + 3*u*t*t * s[i+2] + t**3 * s[i+4] for i in (0, 1))


def flatten(contour, n=24):
    pts = [contour[0]]
    for s in contour[1:]:
        if len(s) == 2:
            pts.append(s)
        else:
            p0 = pts[-1]
            pts += [bez(p0, s, j / n) for j in range(1, n + 1)]
    return pts


def ribbon(spine, half, n=5):
    """Constant-weight stroke along a bezier spine, as smooth cubics."""
    knots, p0 = [], spine[0]
    for s in spine[1:]:
        P = [p0, s[0:2], s[2:4], s[4:6]]
        for j in range(n + 1):
            if j == 0 and knots:
                continue
            t, u = j / n, 1 - j / n
            d = [3*(u*u*(P[1][i]-P[0][i]) + 2*u*t*(P[2][i]-P[1][i]) + t*t*(P[3][i]-P[2][i])) for i in (0, 1)]
            m = math.hypot(*d)
            knots.append((bez(p0, s, t), (d[0]/m, d[1]/m)))
        p0 = P[3]

    def side(sign, ks):
        pts = [((p[0] - sign*half*d[1], p[1] + sign*half*d[0]), d) for p, d in ks]
        for i in (0, -1):  # cut terminals upright, so they follow the slant
            p, dd = ks[i]
            pts[i] = ((p[0], p[1] + sign * half / dd[0]), dd)
        segs = []
        for (a, da), (b, db) in zip(pts, pts[1:]):
            # handle length for a circular arc through a and b
            th = math.acos(max(-1, min(1, da[0]*db[0] + da[1]*db[1])))
            L = math.dist(a, b) * (1/3 if th < 1e-3 else 2*math.tan(th/4) / (3*math.sin(th/2)))
            segs.append((a[0]+da[0]*L, a[1]+da[1]*L, b[0]-db[0]*L, b[1]-db[1]*L, *b))
        return pts[0][0], segs

    a0, a = side(-1, knots)
    b0, b = side(1, [(p, (d[0], d[1])) for p, d in knots])
    # reverse the b side
    pts = [b0] + [s[4:6] for s in b]
    rev = [(s[2], s[3], s[0], s[1], *pts[i]) for i, s in reversed(list(enumerate(b)))]
    return [a0, *a, pts[-1], *rev]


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


def num(v):
    return f"{v:.2f}".rstrip("0").rstrip(".").replace("-0", "0") if abs(v) < .005 else f"{v:.2f}".rstrip("0").rstrip(".")


def d(contours):
    out = []
    for c in contours:
        out.append("M" + " ".join(map(num, c[0])))
        for s in c[1:]:
            out.append(("L" if len(s) == 2 else "C") + " ".join(map(num, s)))
        out.append("Z")
    return "".join(out)


def build(theme, title):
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
    svg = (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{" ".join(map(num, box))}" role="img">\n'
           f"<title>{title}</title>\n{body}</svg>\n")
    return svg, box, body


def strip(box, body, title, logo_w=LOGO_W):
    k = logo_w / box[2]
    tx, ty = (STRIP_W - logo_w) / 2 - box[0] * k, (STRIP_H - box[3] * k) / 2 - box[1] * k
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{STRIP_W}" height="{STRIP_H}" '
            f'viewBox="0 0 {STRIP_W} {STRIP_H}">\n<title>{title}</title>\n'
            f'<rect width="{STRIP_W}" height="{STRIP_H}" fill="{PANEL}"/>\n'
            f'<g transform="translate({tx:.3f} {ty:.3f}) scale({k:.5f})">\n{body}</g>\n</svg>\n')


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", type=Path, default=HERE)
    out = ap.parse_args().out
    title = "Base of ACE"
    for theme in THEMES:
        svg, box, body = build(theme, title)
        path = out / f"base-of-ace-gba-{theme}.svg"
        path.write_text(svg)
        print(path, f"aspect {box[2] / box[3]:.3f}")
        if theme == "dark":
            s = out / "strip-gba.svg"
            s.write_text(strip(box, body, title))
            subprocess.run(["resvg", s, out / "strip-gba-480x130.png"], check=True)


if __name__ == "__main__":
    main()
