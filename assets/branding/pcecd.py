"""Super CD-ROM² costume: fat white letters with a deep edge, on a shiny disc that is tilted, and small round ones for "of".

The orange comes from the plainer Super CD-ROM² wordmark, as this one is only black and white.
"""
from shapely.affinity import rotate, scale, translate
from shapely.geometry import Point, Polygon, box
from shapely.ops import unary_union

from logokit import line, path, rings

THEMES = {"light": ("#ff8a1f", "#ffffff"), "dark": ("#ff9a3c", "#ffffff")}
T, R = 29, 3               # weight, and how round the corners are
EDGE, DEEP = 4.5, (15, 17) # the line around the letters, and how far the edge goes back
TICK = 9                   # the little serif at the upper left, which leans like the ends of the arms

# Glyphs are shapely shapes with the capitals between y = 0 and 100, and their width.


def soft(form):
    return form.buffer(-R).buffer(2 * R).buffer(-R)


def tick(x):
    return Polygon([(x + 5, 0), (x + T, 0), (x + T, 24), (x, 24), (x - TICK, 22), (x - TICK + 6, 0)])


def B():
    x = TICK
    upper = line(25, (x, 12.5), (68, 12.5, 17), (68, 47, 17), (x, 47))
    lower = line(27, (x, 51), (73, 51, 17.5), (73, 86.5, 17.5), (x, 86.5))
    return soft(unary_union([tick(x), box(x, 0, x + T, 100), upper, lower])), 87


def A():
    w = 104
    outer = Polygon([(35, 0), (69, 0), (w, 100), (w - 31, 100), (w - 36, 82), (36, 82), (31, 100), (0, 100)])
    return soft(outer.difference(Polygon([(w / 2, 26), (62, 60), (42, 60)]))), w


def S():
    form = line(28, (80, 14), (16, 14, 16.8), (16, 49, 16.8), (71, 51, 16.8), (71, 86, 16.8), (2, 86), n=16)
    # The ends lean, like those of the E.
    return soft(form.difference(Polygon([(84, 0), (90, 0), (90, 40), (72, 40)])).difference(Polygon([(-5, 60), (9, 60), (0, 100), (-5, 100)]))), 87


def E():
    x = TICK
    arm = lambda y0, y1, end: Polygon([(x, y0), (end, y0), (end - 7, y1), (x, y1)])
    return soft(unary_union([tick(x), box(x, 0, x + T, 100), arm(0, 26, 83), arm(38, 62, 76), arm(74, 100, 83)])), 82


def C():
    outer = scale(Point(0, 0).buffer(1, 48), 52, 51).difference(scale(Point(0, 0).buffer(1, 48), 22, 23))
    form = translate(outer, 52, 50).difference(Polygon([(58, 34), (76, 34), (88, -5), (130, -5), (130, 105), (88, 105), (76, 66), (58, 66)]))
    return soft(form), 84


def small_o():
    return Point(29, 29).buffer(30, 48).difference(Point(29, 29).buffer(14, 48)), 59


def small_f():
    return soft(line(16, (8, 58), (8, 8, 14), (42, 8)).union(box(8, 24, 38, 38))), 40


def word(x, *items):
    out = []
    for glyph, gap in items:
        form, width = glyph()
        x += gap
        out.append(translate(form, x))
        x += width
    return unary_union(out), x


def back(form, dx, dy, steps=24):
    """Everything the shape passes over on its way back."""
    return unary_union([translate(form, dx * i / steps, dy * i / steps) for i in range(steps + 1)])


def build(theme):
    ink, white = THEMES[theme]
    base, x = word(0, (B, 0), (A, 4), (S, 5), (E, 9))
    of, x = word(x + 32, (small_o, 0), (small_f, 6))
    of = translate(of, 0, 42)
    ace, x = word(x + 26, (A, 0), (C, 4), (E, 9))
    letters = base.union(ace)
    fat = back(letters.buffer(EDGE), *DEEP).buffer(3, join_style="mitre").buffer(-3, join_style="mitre")
    # Fill what is left open inside, such as in the C.
    fat = unary_union([Polygon(g.exterior) for g in getattr(fat, "geoms", [fat])])
    middle = x / 2 + 12
    disc = rotate(scale(Point(0, 0).buffer(1, 90), 335, 84), -13, origin=(0, 0))
    disc = translate(disc, middle, 58)
    # Two streaks of light, from the middle out.
    light = [Polygon([(middle + a, 60), (middle + b, 60), (middle + d, -90), (middle + c, -90)]) for a, b, c, d in ((22, 34, 92, 122), (48, 84, 142, 262))]
    light = unary_union(light).intersection(disc.buffer(-8))
    # The small word stands in a gap of the disc, and so do the letters.
    disc = disc.difference(light.buffer(-R).buffer(R)).difference(of.buffer(24).buffer(-13))
    whole = unary_union([disc, fat, of])
    x0, y0, x1, y1 = whole.bounds
    body = path(rings(whole.simplify(.05)), ink, fill_rule="evenodd") + path(rings(letters.simplify(.05)), white, fill_rule="evenodd")
    return (x0, y0, x1 - x0, y1 - y0), body
