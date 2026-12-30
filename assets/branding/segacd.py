"""Sega CD costume: wide capitals with small spurs, cut out of a black bar in a frame of brushed metal, and a tilted disc.

In the original, C and D are the two halves of the disc. Here the C is the left one, and the E is cut
to the shape of the right one.
"""
import math

from shapely.affinity import rotate, scale, translate
from shapely.geometry import Point, Polygon, box
from shapely.ops import transform, unary_union

from logokit import corner, ellipse, flatten, num, path, pen, rings

BLACK = "#08080a"
METAL = {"light": ("#8e8e90", "#c6c6c8", "#f4f4f5"), "dark": ("#939396", "#cacacd", "#ffffff")}
T, H = 24, 13              # weight of stems and bars
SPUR = 4.5                 # how far the little serifs stick out


def shape(*contours):
    """The first contour, without the others."""
    outer, *holes = (Polygon(flatten(c)).buffer(0) for c in contours)
    return outer.difference(unary_union(holes))


def stem(x, w=T, left=True, right=(False, False)):
    """An upright stroke, with spurs at the corners. `right` says which of the upper and lower it has there."""
    out = [box(x, 0, x + w, 100)]
    for y, s, r in ((0, 1, right[0]), (100, -1, right[1])):
        for edge, way, on in ((x, -1, left), (x + w, 1, r)):
            if on:
                out.append(Polygon([(edge - way, y), (edge + way * SPUR, y), (edge + way * SPUR, y + s * 4), (edge, y + s * 10), (edge - way, y + s * 10)]))
    return unary_union(out)


def tip(x, y0, y1, up, down):
    """The end of a bar, which gets taller towards x."""
    return Polygon([(x - 13, y0), (x - 5, y0 - up * .45), (x - 3, y0 - up), (x, y0 - up), (x, y1 + down), (x - 3, y1 + down), (x - 5, y1 + down * .45),
                    (x - 13, y1)])


def bowl(x0, x1, y0, y1, turn, inside):
    m, i0, i1, ix = (y0 + y1) / 2, y0 + H, y1 - H, x1 - T - 1
    return shape([(x0, y0), (turn, y0), corner(turn, y0, x1, y0, x1, m), corner(x1, m, x1, y1, turn, y1), (x0, y1)],
                 [(inside, i0), (turn - 4, i0), corner(turn - 4, i0, ix, i0, ix, m), corner(ix, m, ix, i1, turn - 4, i1), (inside, i1)])


def B():
    s = SPUR
    return unary_union([stem(s), bowl(s + 5, 96, 0, 54, 62, s + T), bowl(s + 5, 103, 41, 100, 66, s + T)]), 103


def A():
    w, k = 124, .44
    c = w / 2
    leg = lambda a, b: Polygon([(c + a, 0), (c + b, 0), (c + b + k * 100, 100), (c + a + k * 100, 100)])
    thick, thin = leg(-14, 12), scale(leg(-9, 10), -1, 1, origin=(c, 0))
    feet = [Polygon([(l, 100), (l, 96), (l + 7, 91), (r - 7, 91), (r, 96), (r, 100)]) for l, r in ((0, 32), (w - 43, w))]
    head = Polygon([(c - 21, 0), (c + 17, 0), (c + 17, 3.5), (c + 11, 9), (c - 12, 9), (c - 21, 3.5)])
    return unary_union([thick, thin, box(32, 63, w - 32, 63 + H), head, *feet]), w


def S():
    stroke = pen((89, 17, -.8, -.5, 33), (75, 9.5, -.93, -.32, 14), (50, 6, -1, 0, 13.5), (14.5, 27, 0, 1, 27), (52, 49, 1, .13, 21),
                 (90.5, 73, 0, 1, 27), (52, 94, -1, 0, 13.5), (24, 89, -.93, -.32, 14), (9, 82, -.8, -.5, 33), n=16)
    return shape(stroke), 104


def E(bottom=True):
    s, end = SPUR, 95
    out = [stem(s, right=(False, not bottom)), box(s, 0, end - 9, H), tip(end - 3, 0, H, 4, 8), box(s, 43, 72, 43 + H), tip(75, 43, 43 + H, 7, 7)]
    if bottom:
        out += [box(s, 100 - H, end - 9, 100), tip(end, 100 - H, 100, 8, 4)]
    return unary_union(out), end


def F():
    return E(False)


def O():
    return shape(ellipse(61, 50, 61, 52), ellipse(61, 50, 61 - T - 3, 52 - H)), 122


def word(x, *items):
    out = []
    for glyph, gap in items:
        form, width = glyph()
        x += gap
        out.append(translate(form, x))
        x += width
    return unary_union(out), x


# ---- the disc ---------------------------------------------------------------

WIDE, HIGH, TILT = 262, 47, -8         # its width and half of its height


def disc():
    """C as the left half of a tilted ring around (0, 0), thick at its end, and an E as tall as the disc is there."""
    round_ = Point(0, 0).buffer(1, 64)
    whole = scale(round_, WIDE / 2, HIGH)
    hole = scale(round_, WIDE / 2 - 46, HIGH - 7)
    ring = rotate(whole.difference(hole), TILT, origin=(0, 0))
    left = ring.intersection(Polygon([(-300, -90), (-4, -90), (-10, 90), (-300, 90)]))

    # Bend the usual E, so that its top and bottom follow the edge of the disc.
    turn = math.radians(TILT)
    a, b, c, s = WIDE / 2, HIGH, math.cos(turn), math.sin(turn)
    wide = a * a * c * c + b * b * s * s

    def bend(xs, ys):
        out = []
        for x, y in zip(xs, ys):
            x = 5 + x
            middle, half = x * s * c * (a * a - b * b) / wide, a * b * math.sqrt(1 - x * x / wide) / math.sqrt(wide)
            out.append((x, middle + (y - 50) / 50 * half))
        return tuple(zip(*out))

    return left, transform(bend, E()[0].segmentize(2))


def build(theme):
    dark, middle, bright = METAL[theme]
    letters, x = word(0, (B, 0), (A, 3), (S, 7), (E, 10), (O, 34), (F, 11))
    letters, x = scale(letters, .88, 1, origin=(0, 0)), x * .88
    a, ax = word(0, (A, 0))
    left, right = disc()
    # The panel on the right, and what is on it.
    p0, pad = x + 22, 12
    a = translate(scale(a, .8, .88, origin=(0, 50)), p0 + pad)
    cx = p0 + pad + ax * .8 + 4 + WIDE / 2 - 1
    marks = unary_union([a, translate(left, cx, 50), translate(right, cx, 50)])
    p1 = translate(right, cx).bounds[2] + pad
    x0, x1, y0, y1 = -19, p1 + 7, -14, 114
    metal = box(x0 - 12, y0 - 12, x1 + 12, y1 + 12).difference(box(x0, y0, x1, y1))
    metal = unary_union([metal, letters, box(p0, y0 + 7, p1, y1 - 7).difference(marks)])
    stops = "".join(f'<stop offset="{o}" stop-color="{c}"/>' for o, c in zip((0, .55, 1), (dark, middle, bright)))
    body = (f'<defs><linearGradient id="metal" gradientUnits="userSpaceOnUse" x1="{num(x0 - 12)}" y1="0" x2="{num(x1 + 12)}" y2="0">{stops}'
            '</linearGradient></defs>\n')
    body += path(rings(box(x0 - 6, y0 - 6, x1 + 6, y1 + 6)), BLACK) + path(rings(metal.simplify(.03)), "url(#metal)", fill_rule="evenodd")
    return (x0 - 12, y0 - 12, x1 - x0 + 24, y1 - y0 + 24), body
