"""TurboGrafx-16 costume: a black poster with tall, narrow letters, each word led by a taller one, around a badge."""
from shapely.affinity import translate
from shapely.ops import unary_union

from logokit import line, path, poly, rings

W, TALL, SHORT, T, R = 33, 100, 76, 11, 13
YELLOW, WHITE, BLACK, ORANGE = "#efe91c", "#fff", "#14140f", "#fb7044"

# Glyphs stand on y = 0, and go up from there. They only know their height.


def B(h):
    m = h * .52
    return [line(T, (0, 0), (W - 2, 0, 9), (W - 2, m - 5), (W - 8, m), (W - 2, m + 5), (W - 2, h, R), (0, h), closed=True),
            line(T, (0, m), (W - 7, m))]


def A(h):
    return [line(T, (0, -T / 2), (0, h, R), (W, h, R), (W, -T / 2)), line(T, (0, h * .42), (W, h * .42))]


def S(h):
    m = h * .5
    return [line(T, (W, h * .74), (W, h, R), (0, h, R), (0, m, R), (W, m, R), (W, 0, R), (0, 0, R), (0, h * .26))]


def E(h):
    return [line(T, (W, h), (0, h, R), (0, 0), (W, 0)), line(T, (0, h * .52), (W - 5, h * .52))]


def C(h):
    return [line(T, (W, h * .7), (W, h, R), (0, h, R), (0, 0, 9), (W, 0, 9), (W, h * .3))]


def word(x, *glyphs):
    """The first letter is taller. Returns the shape and where it ends."""
    out = []
    for i, glyph in enumerate(glyphs):
        out += [translate(g, x) for g in glyph(SHORT if i else TALL)]
        x += W + T + 9
    return unary_union(out), x - 9


def build(theme):
    # The poster looks the same on any background.
    base, x = word(48 + T / 2, B, A, S, E)
    badge, x = x - T / 2 + 18, x + 18 + 124 + 18
    ace, x = word(x, A, C, E)
    letters = base.union(ace)
    width, height, floor = x - T / 2 + 48, 176, 176 / 2 + TALL / 2
    up = lambda shape: [[(px, floor - py) for px, py in ring] for ring in rings(shape)]
    frame = lambda i: [poly((i, i), (width - i, i), (width - i, height - i), (i, height - i))]
    oval = lambda i: [poly(*((px, py, 40 - i) for px, py in ((badge + i, 47 + i), (badge + 124 - i, 47 + i), (badge + 124 - i, 129 - i),
                                                           (badge + i, 129 - i))))]
    o, f = badge + 26, badge + 73
    of = line(8, (o, 71, 4), (o + 32, 71, 4), (o + 32, 105, 4), (o, 105, 4), closed=True).union(
        line(8, (f + 30, 71), (f, 71, 4), (f, 109))).union(line(8, (f, 88), (f + 24, 88)))
    body = path(frame(0), YELLOW) + path(frame(6), WHITE) + path(frame(11), BLACK)
    body += path([[(px - 4.5, py - 4) for px, py in ring] for ring in up(letters)], YELLOW, fill_rule="evenodd")
    body += path(up(letters), WHITE, fill_rule="evenodd")
    body += path(oval(0), ORANGE) + path(oval(4.5), WHITE) + path(oval(8), BLACK) + path(rings(of), ORANGE, fill_rule="evenodd")
    return (0, 0, width, height), body
