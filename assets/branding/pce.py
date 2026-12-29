"""PC Engine costume: rising red letters, first hollow and then solid, with a star, in a broken ring."""
import math

from shapely.affinity import affine_transform, translate
from shapely.geometry import LineString, Polygon
from shapely.ops import unary_union

from logokit import line, path, rings

RED = {"light": "#ec1c2a", "dark": "#f5222f"}
SLANT, RISE = .17, -.13
T, RIM = 15, 8                         # weight of the hollow letters, and of what surrounds them
X, CAP = 58, 84                        # their heights
BIG, FAT = 118, 31                     # height and weight of the solid ones

# Glyphs stand on y = 0, and go up from there. Each is a list of shapes and its width.


def B():
    t, w, h, m = T / 2, 52 - T / 2, CAP - T / 2, CAP * .53
    return [line(T, (t, t), (w, t, 15), (w, m - 3, 9), (w - 7, m), (w - 2, m + 5, 8), (w - 2, h, 15), (t, h), closed=True),
            line(T, (t, m), (w - 8, m))], 52


def a():
    t, w, h, m = T / 2, 48 - T / 2, X - T / 2, 26
    return [line(T, (5, h), (w, h, 14), (w, 0)), line(11, (w, m + 3), (5.5, m + 3, 9), (5.5, 5.5, 9), (w, 5.5))], 48


def s():
    t, w, h, m = T / 2, 45 - T / 2, X - T / 2, X / 2
    return [line(13, (w + 6, h + 1), (t, h + 1, 10), (t, m, 10), (w, m, 10), (w, t - 1, 10), (1, t - 1))], 45


def e():
    t, w, h, m = T / 2, 48 - T / 2, X - T / 2, 26
    return [line(T, (w + 6, t), (t, t, 14), (t, h, 14), (w, h, 14), (w, m - 5)), line(10, (t, m), (w, m))], 48


def o():
    t, w, h = T / 2, 48 - T / 2, X - T / 2
    return [line(T, (t, t, 14), (w, t, 14), (w, h, 14), (t, h, 14), closed=True)], 48


def f():
    h = CAP - T / 2
    return [line(T, (12, 0), (12, h, 14), (38, h)), line(12, (0, X - 6), (34, X - 6))], 36


def A():
    t, w, h = FAT / 2, 88 - FAT / 2, BIG - FAT / 2
    return [line(FAT, (t, 0), (t, h, 26), (w, h, 26), (w, 0)), line(25, (t, 45), (w, 45))], 88


def C():
    t, w, h = FAT / 2, 84 - FAT / 2, BIG - FAT / 2
    return [line(FAT, (w, 74), (w, h, 26), (t, h, 26), (t, t, 26), (w, t, 26), (w, 44))], 84


def E():
    t, h = FAT / 2, BIG - FAT / 2
    return [line(FAT, (76, h), (t, h, 20), (t, t, 20), (76, t)), line(25, (t, BIG / 2), (69, BIG / 2))], 76


def word(x, *items):
    out = []
    for glyph, gap in items:
        shapes, width = glyph()
        x += gap
        out += [translate(g, x) for g in shapes]
        x += width
    return unary_union(out), x


def star(cx, cy, turn, *reaches):
    """Four long points, with the sides between them pulled in."""
    points = []
    for i, reach in enumerate(reaches):
        for r, at in ((reach, i * 90), (11, i * 90 + 45)):
            points.append((cx + r * math.cos(math.radians(turn + at)), cy + r * math.sin(math.radians(turn + at))))
    return Polygon(points)


def build(theme):
    hollow, x = word(0, (B, 0), (a, 13), (s, 12), (e, 11), (o, 36), (f, 11))
    solid, x = word(x + 34, (A, 0), (C, 9), (E, 9))
    lean = lambda shape: affine_transform(shape, [1, SLANT, RISE, -1 + RISE * SLANT, 0, 0])
    hollow, solid = lean(hollow), lean(translate(solid, 0, -14))
    spark = star(478, -38, -24, 122, 40, 112, 40)
    rim = hollow.buffer(RIM, join_style="round")
    # Close what would only be slits between the letters.
    rim = rim.buffer(4).buffer(-4)
    ring = Polygon([(352 + 392 * math.cos(math.radians(i)), -86 + 100 * math.sin(math.radians(i))) for i in range(360)]).exterior
    ring = LineString(ring.coords).buffer(3)
    words = rim.difference(hollow).union(solid)
    around = unary_union([rim, solid, spark]).buffer(9)
    whole = unary_union([ring.difference(around), words.difference(spark.buffer(6)), spark])
    # Without the splinters that the star leaves.
    whole = unary_union([g for g in getattr(whole, "geoms", [whole]) if g.area > 300]).simplify(.05)
    x0, y0, x1, y1 = whole.bounds
    return (x0, y0, x1 - x0, y1 - y0), path(rings(whole), RED[theme], fill_rule="evenodd")
