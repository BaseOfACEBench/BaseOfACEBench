"""Shared drawing helpers for the "Base of ACE" logo family.

Lettering is original and built from parameters: no font is involved.
Units: cap height = 100, y points down, baseline at y = 100.
"""
import math

TITLE = "Base of ACE"
PANEL = "#121218"
STRIP_W, STRIP_H, LOGO_W, LOGO_H = 480, 130, 416, 122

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


def pen(*knots, n=8):
    """Stroke that changes weight. Knots are (x, y, direction x, direction y, weight)."""
    pts = []
    for (x0, y0, u0, v0, w0), (x1, y1, u1, v1, w1) in zip(knots, knots[1:]):
        (u0, v0), (u1, v1) = ((u / math.hypot(u, v), v / math.hypot(u, v)) for u, v in ((u0, v0), (u1, v1)))
        # Handles as in a quarter of an ellipse.
        a, b = (K * abs((x1 - x0) * u + (y1 - y0) * v) for u, v in ((u0, v0), (u1, v1)))
        P = [(x0, y0), (x0 + a * u0, y0 + a * v0), (x1 - b * u1, y1 - b * v1), (x1, y1)]
        for j in range(1 if pts else 0, n + 1):
            t, u = j / n, 1 - j / n
            q = [3 * (u*u*(P[1][i]-P[0][i]) + 2*u*t*(P[2][i]-P[1][i]) + t*t*(P[3][i]-P[2][i])) for i in (0, 1)]
            m, half = math.hypot(*q), (w0 + (w1 - w0) * t * t * (3 - 2 * t)) / 2
            x, y = bez(P[0], (*P[1], *P[2], *P[3]), t)
            pts.append(((x + half * q[1] / m, y - half * q[0] / m), (x - half * q[1] / m, y + half * q[0] / m)))

    def smooth(line):
        """Cubics through the points, which are close together."""
        ends = [line[0], *line, line[-1]]
        return [(b[0] + (c[0] - a[0]) / 6, b[1] + (c[1] - a[1]) / 6, c[0] - (e[0] - b[0]) / 6, c[1] - (e[1] - b[1]) / 6, *c)
                for a, b, c, e in zip(ends, ends[1:], ends[2:], ends[3:])]

    left, right = [p[0] for p in pts], [p[1] for p in reversed(pts)]
    return [left[0], *smooth(left), right[0], *smooth(right)]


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


def line(weight, *vertices, closed=False, n=10):
    """An even stroke with square ends, as a shapely shape. Its bends are rounded where vertices have a radius."""
    from shapely.geometry import LineString, Polygon
    if closed:
        ring = Polygon(flatten(poly(*vertices), n))
        return ring.buffer(weight / 2, join_style="mitre").difference(ring.buffer(-weight / 2, join_style="mitre"))
    first, *middle, last = vertices
    points = [first[:2]]
    for i, v in enumerate(middle, 1):
        if len(v) == 2:
            points.append(v)
            continue
        near = [math.dist(v[:2], vertices[j][:2]) for j in (i - 1, i + 1)]
        a, b = (tuple(v[k] + (vertices[j][k] - v[k]) * v[2] / l for k in (0, 1)) for j, l in zip((i - 1, i + 1), near))
        points += flatten([a, corner(*a, *v[:2], *b)], n)
    return LineString([*points, last[:2]]).buffer(weight / 2, cap_style="flat", join_style="mitre")


def rings(shape):
    """The contours of a shapely shape."""
    parts = [g for g in getattr(shape, "geoms", [shape]) if not g.is_empty]
    return [[tuple(p[:2]) for p in ring.coords[:-1]] for g in parts for ring in (g.exterior, *g.interiors)]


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
    k = min(logo_w / box[2], LOGO_H / box[3])
    tx, ty = (STRIP_W - box[2] * k) / 2 - box[0] * k, (STRIP_H - box[3] * k) / 2 - box[1] * k
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{STRIP_W}" height="{STRIP_H}" '
            f'viewBox="0 0 {STRIP_W} {STRIP_H}">\n<title>{TITLE}</title>\n'
            f'<rect width="{STRIP_W}" height="{STRIP_H}" fill="{PANEL}"/>\n'
            f'<g transform="translate({tx:.3f} {ty:.3f}) scale({k:.5f})">\n{body}</g>\n</svg>\n')
