"""Shared drawing helpers for the "Base of ACE" logo family.

Lettering is original and built from parameters: no font is involved.
Units: cap height = 100, y points down, baseline at y = 100.
"""
import math

TITLE = "Base of ACE"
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


def poly(*vertices, k=K):
    """Polygon with rounded corners: vertices are (x, y) or (x, y, radius)."""
    n, out = len(vertices), []
    for i, v in enumerate(vertices):
        r = v[2] if len(v) > 2 else 0
        x, y = v[:2]
        if not r:
            out.append((x, y))
            continue
        ends = []
        a, b = vertices[i - 1][:2], vertices[(i + 1) % n][:2]
        u = [(p[0] - x, p[1] - y) for p in (a, b)]
        la, lb = (math.hypot(*q) for q in u)
        cos = (u[0][0] * u[1][0] + u[0][1] * u[1][1]) / (la * lb)
        half = math.acos(max(-1, min(1, cos))) / 2
        t = r / math.tan(half)                       # tangent length of the fillet
        turn = math.pi - 2 * half
        kk = 4 / 3 * math.tan(turn / 4) / math.tan(turn / 2) * k / K
        for q, l in zip(u, (la, lb)):
            ends.append((x + q[0] / l * t, y + q[1] / l * t))
        out += [ends[0], corner(*ends[0], x, y, *ends[1], kk)]
    # A contour must start with a point; rotate if a curve ended up first.
    return out


def spade(cx, cy, h, lean=0.0):
    """The family's own emblem: an ace-of-spades pip, h tall, for slots that held a company mark."""
    pip = [(0, -50), (9, -31, 41, -15, 41, 11), (41, 31, 17, 35, 6, 20), (7, 34, 12, 43, 21, 50), (-21, 50),
           (-12, 43, -7, 34, -6, 20), (-17, 35, -41, 31, -41, 11), (-41, -15, -9, -31, 0, -50)]
    k = h / 100
    return place([pip], lambda x, y: (cx + (x - lean * y) * k, cy + y * k))[0]


def place(contours, f):
    """Map every point of the contours through f(x, y)."""
    return [[tuple(v for i in range(0, len(s), 2) for v in f(s[i], s[i + 1])) for s in c] for c in contours]


def set_line(items, slant=0.0):
    """Lay out (glyph, gap) pairs; returns outers, counters and the advance width."""
    outers, holes, x = [], [], 0.0
    for glyph, gap in items:
        o, c, adv = glyph()
        x += gap
        f = lambda px, py, x=x: (x + px + slant * (100 - py), py)
        outers += place(o, f)
        holes += place(c, f)
        x += adv
    return outers, holes, x


def bounds(contours):
    pts = [p for c in contours for p in flatten(c)]
    xs, ys = zip(*pts)
    return min(xs), min(ys), max(xs), max(ys)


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


def path(contours, fill, **attrs):
    extra = "".join(f' {k.replace("_", "-")}="{v}"' for k, v in attrs.items())
    return f'<path fill="{fill}"{extra} d="{d(contours)}"/>\n'


def document(box, body):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{" ".join(map(num, box))}" role="img">\n'
            f"<title>{TITLE}</title>\n{body}</svg>\n")


def strip(box, body, logo_w=LOGO_W):
    k = logo_w / box[2]
    tx, ty = (STRIP_W - logo_w) / 2 - box[0] * k, (STRIP_H - box[3] * k) / 2 - box[1] * k
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{STRIP_W}" height="{STRIP_H}" '
            f'viewBox="0 0 {STRIP_W} {STRIP_H}">\n<title>{TITLE}</title>\n'
            f'<rect width="{STRIP_W}" height="{STRIP_H}" fill="{PANEL}"/>\n'
            f'<g transform="translate({tx:.3f} {ty:.3f}) scale({k:.5f})">\n{body}</g>\n</svg>\n')
