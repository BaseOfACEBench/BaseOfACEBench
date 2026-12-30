"""Neo Geo Pocket Color costume: thin, even capitals around a tall red letter that leans back, with three rays of color.

In the original the red letter is a P that curls up inside. Here it is the A of ACE, whose crossbar does that.
"""
import math

from shapely.affinity import rotate, scale, translate
from shapely.geometry import LineString, Point, Polygon, box
from shapely.ops import unary_union

from logokit import line, path, rings

THEMES = {
    # letters, tall letter, then the other two rays
    "light": ("#2a0064", "#e91c2e", "#008c84", "#00adfb"),
    "dark": ("#a58bff", "#ff3346", "#12b3a8", "#22b8ff"),
}
T = 11.5                   # weight
H = 100 - T / 2            # the last line of a capital, which starts at T / 2


def ring(w):
    """A round letter's outline, a little taller than the others."""
    outer = scale(Point(0, 0).buffer(1, 48), w / 2, 51)
    return translate(outer.difference(scale(Point(0, 0).buffer(1, 48), w / 2 - T, 51 - T)), w / 2, 50)


def B():
    t, m = T / 2, 47
    return [line(T, (t, t), (52, t, 20), (52, m, 20), (t, m)), line(T, (t, m), (58, m, 23), (58, H, 23), (t, H)),
            box(0, 0, T, 100)], 63.75


def A():
    k = .46                # how far a leg runs for each unit down
    w = 2 * (k * 100 + 6)
    leg = Polygon([(w / 2 - 6, 0), (w / 2 + 6.4, 0), (T * 1.12, 100), (0, 100)])
    return [leg, scale(leg, -1, 1, origin=(w / 2, 0)), box(25, 62, w - 25, 62 + T - 1)], w


def S():
    t = T / 2
    curve = lambda cx, cy, rx, ry, a, b: [(cx + rx * math.cos(math.radians(i)), cy + ry * math.sin(math.radians(i)))
                                          for i in range(a, b, 6 if b > a else -6)]
    # Two bows, from the upper end to the lower one.
    points = curve(31, 27, 23.5, 22.5, -28, -240) + curve(32, 73, 26, 22.5, -50, 152)
    return [LineString(points).buffer(t, cap_style="flat")], 63


def E():
    return [box(0, 0, T, 100), box(0, 0, 55, T), box(0, 44, 52, 44 + T), box(0, 100 - T, 55, 100)], 55


def F():
    return [box(0, 0, T, 100), box(0, 0, 53, T), box(0, 45, 49, 45 + T)], 53


def O():
    return [ring(104)], 104


def C():
    return [ring(104).difference(Polygon([(52, 50), (160, -22), (160, 122)]))], 97


def tall():
    """The red A and the rays around its top, which is at (0, 0)."""
    # One stroke goes up to a corner, over a round shoulder and down. The crossbar comes off that and curls up.
    stroke = line(18, (-52, 154), (-12, 0), (32, 0, 26), (66, 144), n=16)
    curl = line(18, (54, 102), (-11, 102), (0, 58), (22, 58))
    lean = lambda form: rotate(form, -19, origin=(0, 0))
    rays = []
    for turn, a, b in ((0, 7, 13), (30, 7, 12), (60, 7, 12)):
        ray = rotate(Polygon([(-a, -58), (a, -58), (b, -100), (-b, -100)]), turn, origin=(0, 0))
        rays.append(translate(ray, 14, 34))
    return lean(unary_union([stroke, curl])), rays


def beside(form, other, gap):
    """Where a form has to move to, so that it is this far to the right of the other."""
    x = other.bounds[0] - form.bounds[0]
    while translate(form, x).distance(other) < gap or translate(form, x).bounds[2] < other.bounds[2]:
        x += .5
    return x


def word(x, *items):
    out = []
    for glyph, gap in items:
        shapes, width = glyph()
        x += gap
        out += [translate(s, x) for s in shapes]
        x += width
    return unary_union(out), x


def build(theme):
    ink, red, *others = THEMES[theme]
    first, x = word(0, (B, 0), (A, 5), (S, 7), (E, 12), (O, 34), (F, 12))
    form, rays = tall()
    dx = beside(form, first, 36)
    form, rays = translate(form, dx, -24), [translate(ray, dx, -24) for ray in rays]
    second, width = word(0, (C, 0), (E, 12))
    x = beside(second, unary_union([form, *rays]), 13)
    second, x = translate(second, x), x + width
    body = path(rings(first.union(second)), ink, fill_rule="evenodd") + path(rings(form), red, fill_rule="evenodd")
    for ray, color in zip(rays, (red, *others)):
        body += path(rings(ray), color)
    top, low = min(r.bounds[1] for r in rays), form.bounds[3]
    return (0, top, x, low - top), body
