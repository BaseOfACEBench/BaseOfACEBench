"""Nintendo 64 costume: heavy blue capitals with small red ones raised after them, and a solid in four colors.

The solid is four A's around a square, which meet at their feet. The colors follow the original's rules. Flat sides are
green if they face left and blue if they face right, and level tops are yellow. Slopes that face up are green if they
lean left and red if they lean right. Those that face down are red if they lean left. The original shows none that face
down and lean right. Here they are blue, like what shows in the same place there.
"""
import math

from shapely.affinity import affine_transform
from shapely.geometry import MultiPoint, Polygon, box
from shapely.ops import unary_union

from logokit import K, corner, ellipse, flatten, path, pen, rings

THEMES = {
    # word, raised letters, then the solid: left, right, level, and the red of some slopes
    "light": ("#0222a9", "#fe2015", "#069330", "#011da9", "#ffc001", "#fe2015"),
    "dark": ("#4467ff", "#ff3a2e", "#0aa83a", "#2447e8", "#ffc814", "#ff3a2e"),
}

# ---- lettering --------------------------------------------------------------
# Each glyph is a shapely shape between y = 0 and 100, and its width.

STEM = 34


def shape(*contours):
    """The first contour, without the others."""
    outer, *holes = (Polygon(flatten(c)) for c in contours)
    return outer.difference(unary_union(holes))


def curve(start, *turns, k=K):
    """Quarter turns, each (corner x, corner y, end x, end y)."""
    out = [start]
    for cx, cy, x, y in turns:
        out.append(corner(*out[-1][-2:], cx, cy, x, y, k))
    return out


def B():
    outer = [(0, 0), *curve((44, 0), (72, 0, 72, 25), (72, 43, 55, 47.5), (76, 52, 76, 72), (76, 100, 45, 100)), (0, 100)]
    upper = [(STEM - 1, 21), *curve((38, 21), (45, 21, 45, 30), (45, 39, 38, 39)), (STEM - 1, 39)]
    lower = [(STEM - 1, 58), *curve((38, 58), (47, 58, 47, 68), (47, 79, 38, 79)), (STEM - 1, 79)]
    return shape(outer, upper, lower), 76


def A():
    w, top, leg = 98, 40, 30
    k = (w - top) / 200                       # run of a side for a rise of 1
    inner = lambda y: leg + k * (100 - y)     # the inside of the left one
    outer = [(0, 100), ((w - top) / 2, 0), ((w + top) / 2, 0), (w, 100), (w - inner(100), 100), (w - inner(81), 81),
             (inner(81), 81), (inner(100), 100)]
    return shape(outer, [(w / 2, 100 - (w / 2 - leg) / k), (w - inner(62), 62), (inner(62), 62)]), w


def S():
    stroke = pen((67, 13.5, -1, -.12, 25), (39, 11.5, -1, 0, 24), (17, 30, 0, 1, 34), (37, 50, 1, .42, 31),
                 (57, 70, 0, 1, 34), (34, 88.5, -1, 0, 24), (3, 85, -1, -.2, 25), n=20)
    # Its inner edge crosses itself in the tight bends, so join it from short pieces.
    edge = flatten(stroke, 1)
    pieces = [MultiPoint([edge[i], edge[i + 1], edge[-i - 2], edge[-i - 1]]).convex_hull for i in range(len(edge) // 2 - 1)]
    return unary_union(pieces).buffer(3).buffer(-3), 74


def E(middle=54):
    return unary_union([box(0, 0, STEM, 100), box(0, 0, 61, 23), box(0, 39, middle, 61), box(0, 77, 62, 100)]), 62


def F():
    return unary_union([box(0, 0, STEM, 100), box(0, 0, 60, 23), box(0, 41, 55, 63)]), 60


def O():
    return shape(ellipse(48, 50, 48, 51.5, .62), ellipse(48, 50, 13, 28, .62)), 96


def C():
    ring = shape(ellipse(48, 50, 48, 51.5, .62), ellipse(50, 50, 16, 28, .62))
    return unary_union([ring.difference(box(48, 0, 100, 100)), ring.intersection(box(48, -5, 80, 27.5)),
                        ring.intersection(box(48, 72.5, 80, 105))]), 80


def word(*items):
    out, x = [], 0
    for glyph, gap in items:
        form, width = glyph()
        x += gap
        out.append(affine_transform(form, [1, 0, 0, 1, x, 0]))
        x += width
    return unary_union(out), x


# ---- the solid --------------------------------------------------------------
# A point is (to the right and back, to the left and back, up). The corner in front is at (0, 0, 0).

SIDE, HEIGHT, WALL = 100, 112, 26            # WALL is how thick the letters are
FOOT, TOP = 27, 34                           # width of an A's feet, and of its tip
BAR = (24, 41)                               # its crossbar, from the floor
LOOK = math.radians(22.5)                    # how far down we look


def screen(u, v, z):
    return (u - v) * math.sqrt(.5), -(u + v) * math.sqrt(.5) * math.sin(LOOK) - z * math.cos(LOOK)


def depth(u, v, z):
    return (u + v) * math.sqrt(.5) * math.cos(LOOK) - z * math.sin(LOOK)


def letter():
    """An A, as (across, up). Corners go around it, and then around its hole."""
    edge = (SIDE - TOP) / 2
    lean = edge / HEIGHT
    left = lambda z: FOOT + lean * z          # the inside of the left leg
    right = lambda z: SIDE - left(z)
    low, high = BAR
    outer = [(0, 0), (edge, HEIGHT), (SIDE - edge, HEIGHT), (SIDE, 0), (right(0), 0), (right(low), low), (left(low), low),
             (left(0), 0)]
    return outer, [(left(high), high), (right(high), high), (SIDE / 2, (SIDE / 2 - FOOT) / lean)]


def faces():
    """Every flat side of the solid, as its color's number, its corners, and those of its hole."""
    # The four walls: where a point of the letter is, this deep into the wall.
    walls = [(3, lambda a, z, t: (a, t, z)), (2, lambda a, z, t: (t, a, z)),
             (3, lambda a, z, t: (a, SIDE - t, z)), (2, lambda a, z, t: (SIDE - t, a, z))]
    outer, hole = letter()
    for color, at in walls:
        for t in (0, WALL):
            yield color, [at(*p, t) for p in outer], [at(*p, t) for p in hole]
        for loop in (outer, hole):
            for (a, z), (b, y) in zip(loop, loop[1:] + loop[:1]):
                if z == y:
                    kind = 4
                elif b > a:                   # faces up, and leans left if the letter's front faces right
                    kind = 2 if color == 3 else 5
                else:
                    kind = 5 if color == 3 else 3
                yield kind, [at(a, z, 0), at(b, y, 0), at(b, y, WALL), at(a, z, WALL)], []


def solid():
    """What shows of each color."""
    flat = []
    for color, points, hole in faces():
        seen = Polygon([screen(*p) for p in points], [[screen(*p) for p in hole]] if hole else [])
        if seen.area < 1e-6:
            continue                          # seen from the edge
        # Its depth is a plane over the screen. Get it from three corners.
        (x0, y0), (x1, y1), (x2, y2) = (screen(*p) for p in points[:3])
        d0, d1, d2 = (depth(*p) for p in points[:3])
        det = (x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)
        a = ((d1 - d0) * (y2 - y0) - (d2 - d0) * (y1 - y0)) / det
        b = ((x1 - x0) * (d2 - d0) - (x2 - x0) * (d1 - d0)) / det
        flat.append((color, seen, (a, b, d0 - a * x0 - b * y0)))
    shown = {}
    for color, seen, plane in flat:
        for _, other, front in flat:
            # The part of the screen where the other one is nearer.
            a, b, c = (p - q for p, q in zip(plane, front))
            size = math.hypot(a, b)
            if size < 1e-9:
                nearer = other if c > 1e-6 else None
            else:
                a, b, c = a / size, b / size, c / size - 1e-6
                x, y, far = -a * c, -b * c, 1000
                nearer = other.intersection(Polygon([
                    (x - b * far, y + a * far), (x + b * far, y - a * far),
                    (x + b * far + a * far, y - a * far + b * far), (x - b * far + a * far, y + a * far + b * far)]))
            if nearer is not None and not nearer.is_empty:
                seen = seen.difference(nearer)
        shown[color] = unary_union([shown.get(color, Polygon()), seen])
    return shown


def clean(form):
    """Without slivers, and without points on straight lines."""
    form = form.buffer(.01, join_style="mitre").buffer(-.01, join_style="mitre").simplify(.02)
    return unary_union([g for g in getattr(form, "geoms", [form]) if g.area > .5])


SYMBOL, GUTTER, RAISED, RISE = 220, 34, .8, 27


def build(theme):
    colors = THEMES[theme]
    parts = solid()
    x0, y0, x1, y1 = unary_union(list(parts.values())).bounds
    k = SYMBOL / (y1 - y0)
    top = 50 - RISE / 2 - SYMBOL / 2
    put = lambda form: affine_transform(form, [k, 0, 0, k, -x0 * k, top - y0 * k])
    # Under all of it, to leave no seams.
    whole = clean(put(unary_union(list(parts.values()))).buffer(-.4, join_style="mitre"))
    body = path(rings(whole), colors[3])
    for color, form in sorted(parts.items()):
        body += path(rings(clean(put(form))), colors[color], fill_rule="evenodd")
    big, width = word((B, 0), (A, 3), (S, 4), (E, 8), (O, 34), (F, 8))
    small, more = word((A, 0), (C, 3), (E, 8))
    x = (x1 - x0) * k + GUTTER
    body += path(rings(affine_transform(big, [1, 0, 0, 1, x, 0])), colors[0], fill_rule="evenodd")
    x += width + 8
    body += path(rings(affine_transform(small, [RAISED, 0, 0, RAISED, x, -RISE])), colors[1], fill_rule="evenodd")
    return (0, top, x + more * RAISED, SYMBOL), body
