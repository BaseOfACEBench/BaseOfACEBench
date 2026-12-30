"""Saturn costume, after the Japanese logo: flared capitals that run into each other, a tall red S, and a ringed planet."""
from shapely.affinity import translate
from shapely.geometry import LineString, Point, Polygon, box
from shapely.ops import unary_union

from logokit import corner, ellipse, flatten, num, path, pen, rings

THEMES = {
    # letters and rings, the top of the S, then the planet from its highlight to its edge
    "light": ("#0a0a0c", "#ff003c", ("#ffffff", "#8fa6d6", "#2f59a8", "#0f409a")),
    "dark": ("#f4f4f6", "#ff1f4b", ("#ffffff", "#9db6ea", "#3c6bc6", "#1b4fb4")),
}
STEM, THIN = 31, 7         # weight of thick and thin strokes
R = 3.1                    # every corner is a little round

# Glyphs are shapely shapes with the capitals between y = 0 and 100, and their width.


def shape(*contours):
    """The first contour, without the others."""
    outer, *holes = (Polygon(flatten(c)).buffer(0) for c in contours)
    return outer.difference(unary_union(holes))


def soft(form):
    """Round the corners, inside and out. Thin strokes are kept."""
    return form.buffer(R).buffer(-2 * R).buffer(R).union(form.buffer(-.6).buffer(.6)).buffer(R).buffer(-R)


def stem(x, w=STEM, head=(12, 0), foot=(12, 12)):
    """An upright stroke. Head and foot are how far its serifs reach to the left and right."""
    parts = [box(x, 0, x + w, 100)]
    for y, s, sides in ((0, 1, head), (100, -1, foot)):
        for edge, way, reach in ((x, -1, sides[0]), (x + w, 1, sides[1])):
            if reach:
                parts.append(shape([(edge - way, y), (edge + way * reach, y), (edge + way * reach, y + s * 4.5),
                                    corner(edge + way * reach, y + s * 4.5, edge, y + s * 5, edge, y + s * 19),
                                    (edge - way, y + s * 19)]))
    return unary_union(parts)


def bowl(x0, x1, y0, y1, turn, inside):
    """Half of a round shape on the right of a stem."""
    m, i0, i1, ix = (y0 + y1) / 2, y0 + THIN, y1 - THIN, x1 - STEM + 2
    return shape([(x0, y0), (turn, y0), corner(turn, y0, x1, y0, x1, m), corner(x1, m, x1, y1, turn, y1), (x0, y1)],
                 [(inside, i0), (turn - 9, i0), corner(turn - 9, i0, ix, i0, ix, m), corner(ix, m, ix, i1, turn - 9, i1),
                  (inside, i1)])


def B():
    s = 12
    return soft(unary_union([stem(s, foot=(12, 0)), bowl(s + 9, 86, 0, 52, 52, s + STEM), bowl(s + 9, 95, 45, 100, 56, s + STEM)])), 95


def A():
    """No crossbar, as in the original."""
    apex, k = 55, .5       # k is how far a leg runs for each unit down
    left = [(apex - 4, -7), (apex + 5, -7), (apex + 7, 32), (apex + 7 - k * 50, 82), corner(apex + 7 - k * 50, 82, 30, 91, 42, 96), (42, 100), (0, 100)]
    right = [(apex - 4, -7), (apex + 5, -7), (apex + 5 + k * 87, 80), corner(apex + 5 + k * 87, 80, 104, 95, 114, 96), (114, 100), (74, 100),
             (74, 96), corner(74, 96, 86, 92, apex + 7 + k * 50, 82), (apex + 7, 32)]
    return soft(unary_union([shape(left), shape(right)])), 112


def arm(x, end, y, s):
    """An arm of the E that starts thin and ends in a wedge. s is 1 for the upper one, and -1 for the lower."""
    return shape([(x, y), (end - 7, y), (end, y + s * 30), (end - 5, y + s * 31),
                  corner(end - 5, y + s * 31, end - 24, y + s * THIN, x + 12, y + s * THIN, .7), (x, y + s * THIN)])


def tongue(x, end, y):
    return shape([(x, y - 3), corner(x, y - 3, end - 16, y - 7, end, y - 20), (end, y + 20), corner(end, y + 20, end - 16, y + 7, x, y + 3)])


def E():
    return soft(unary_union([stem(12, foot=(12, 0)), arm(38, 96, 0, 1), arm(38, 98, 100, -1), tongue(40, 80, 50)])), 98


def F():
    return soft(unary_union([stem(12), arm(38, 92, 0, 1), tongue(40, 78, 51)])), 90


def O():
    return shape(ellipse(53, 50, 53, 53), ellipse(53, 50, 53 - STEM - 1, 53 - THIN)), 106


def C():
    ring = shape(ellipse(54, 50, 54, 53), ellipse(60, 50, 60 - STEM - 1, 53 - THIN))
    ring = ring.difference(box(58, -9, 200, 200))
    low = pen((54, 99.5, 1, 0, 7), (80, 92, .84, -.54, 8), (98, 76, .62, -.78, 4.5))
    return soft(unary_union([ring, arm(54, 97, -3, 1), shape(low)])), 100


def S():
    """Twice as tall as the others."""
    form = shape(pen((62, -66, -1, .5, 6), (17, -2, 0, 1, 34), (33, 52, .42, 1, 35), (49, 106, 0, 1, 33), (4, 166, -1, .5, 6), n=20))
    return form.union(Point(62, -66).buffer(3.2)).union(Point(4, 166).buffer(3.2)), 64


def word(x, *items):
    """The shape, each glyph's own shape and place, and where it ends."""
    out = []
    for glyph, gap in items:
        form, width = glyph()
        x += gap
        out.append(translate(form, x))
        x += width
    return out, x


# ---- the planet -------------------------------------------------------------

BALL, WEIGHT = 56, 13.5    # its radius, and the weight of the rings


def planet():
    """The rings behind the ball, and the one that passes in front. The ball is around (0, 0)."""
    curve = lambda *c: LineString(flatten(c)).buffer(WEIGHT / 2)
    ends = [curve((-44, -20), (-66, -13, -84, -1, -84, 9)), curve((82, -11), (82, -1, 66, 12, 44, 20)),
            curve((8, -44), (26, -46, 44, -47, 64, -45)), curve((-8, 44), (-26, 47, -44, 46, -66, 43))]
    front = curve((-84, 9), (-84, 17, -72, 20, -56, 15), (-20, 5, 20, -11, 50, -18), (68, -22, 82, -21, 82, -11))
    ball = Point(0, 0).buffer(BALL, 48)
    return unary_union(ends).difference(ball.buffer(.6)), front


def build(theme):
    ink, red, blues = THEMES[theme]
    ends, front = planet()
    left = min(ends.bounds[0], front.bounds[0])
    cx, cy = -left, 50
    x = front.bounds[2] - left + 14
    first, x = word(x, (B, 0), (A, -8), (S, -17))
    second, x = word(x, (E, -13), (O, 34), (F, 2), (A, 27), (C, -13), (E, -4))
    *first, tall = first
    top, low = tall.bounds[1], tall.bounds[3]
    stops = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in zip((0, .4, .8, 1), blues))
    body = (f'<defs><radialGradient id="ball" gradientUnits="userSpaceOnUse" cx="{num(cx + 14)}" cy="{num(cy - 18)}" r="68">{stops}'
            f'</radialGradient><linearGradient id="tall" gradientUnits="userSpaceOnUse" x1="0" y1="{num(top)}" x2="0" y2="100">'
            f'<stop offset="0" stop-color="{red}"/><stop offset=".3" stop-color="{red}"/><stop offset="1" stop-color="{ink}"/>'
            '</linearGradient></defs>\n')
    put = lambda form: rings(translate(form, cx, cy).simplify(.03))
    body += path(put(ends), ink) + f'<circle cx="{num(cx)}" cy="{num(cy)}" r="{BALL}" fill="url(#ball)"/>\n' + path(put(front), ink)
    body += path(rings(unary_union(first + second).simplify(.03)), ink, fill_rule="evenodd")
    body += path(rings(tall.simplify(.03)), "url(#tall)")
    return (0, top, x, low - top), body
