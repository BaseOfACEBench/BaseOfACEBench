"""Master System costume: red serif letters, thick and thin, set so tight that they nearly touch."""
from logokit import bounds, corner, ellipse, path, pen, place

T, THIN, SLAB = 14, 5, 4.6 # stem, hairline and serif weight
X = 29                     # top of the small letters
MID = (X + 100) / 2

THEMES = {"light": "#f00a14", "dark": "#ff2a2a"}

# A glyph is a list of parts and its width. Parts may overlap: each is a list of contours, where the later are holes.


def stem(x, top=0, foot=(13, 13), head=(0, 0)):
    """An upright stroke. Feet and heads are how far the serifs reach to the left and right."""
    r = x + T
    out = [(x, 50)]
    for y, s, (left, right) in ((top, 1, head), (100, -1, foot)):
        a = [(x, y + s * 14), corner(x, y + s * 14, x, y + s * SLAB, x - left, y + s * SLAB), (x - left, y)] if left else [(x, y)]
        b = [(r + right, y), (r + right, y + s * SLAB), corner(r + right, y + s * SLAB, r, y + s * SLAB, r, y + s * 14)] \
            if right else [(r, y)]
        if s == 1:
            out += a + b
        else:
            # The foot is drawn from right to left.
            out += ([(r, y - 14), corner(r, y - 14, r, y - SLAB, r + right, y - SLAB), (r + right, y)] if right else [(r, y)])
            out += ([(x - left, y), (x - left, y - SLAB), corner(x - left, y - SLAB, x, y - SLAB, x, y - 14)] if left else [(x, y)])
    return [out]


def bowl(x0, x1, y0, y1, turn, inside):
    """Half of a round shape on the right of a stem, with its hole."""
    m = (y0 + y1) / 2
    i0, i1 = y0 + SLAB, y1 - SLAB
    return [[(x0, y0), (turn, y0), corner(turn, y0, x1, y0, x1, m, .58), corner(x1, m, x1, y1, turn, y1, .58), (x0, y1)],
            [(inside, i0), (turn - 2, i0), corner(turn - 2, i0, x1 - T - 1, i0, x1 - T - 1, m, .6),
             corner(x1 - T - 1, m, x1 - T - 1, i1, turn - 2, i1, .6), (inside, i1)]]


def B():
    s = 12
    return [stem(s, foot=(12, 0), head=(12, 0)), bowl(s + 6, 65, 0, 50.6, 40, s + T), bowl(s + 6, 73, 46, 100, 42, s + T)], 73


def a():
    s = 38
    return [[pen((8.5, 45, .1, -1, 8), (27, X + 1.5, 1, 0, THIN), (s + T / 2, 52, 0, 1, T), (s + T / 2, 84, 0, 1, T),
                 (57, 96.8, 1, .1, 6.5), (64, 96.6, 1, -.1, 5))],
            [ellipse(11.5, 46.5, 7.6, 7.6)],
            [pen((s + 3, 57, -1, .35, THIN), (7.5, 81, 0, 1, T), (22, 96.5, 1, 0, 9), (s + 3, 86, .7, -.7, THIN))]], 64


def s():
    return [[pen((42.6, 48, -.25, -1, 3), (23, X + 1.2, -1, 0, THIN), (8, 45, 0, 1, 11), (25, 63.5, 1, .42, 15.5),
                 (42, 82, 0, 1, 11), (24, 98.8, -1, 0, THIN), (3.4, 81, -.25, -1, 3))],
            [[(43.5, X - 1), (45, 52), (40.5, 52), (37, X + 5), (40, X - 1)]],
            [[(1, 101), (0, 76), (4.5, 76), (9, 95), (5, 101)]]], 48


def e():
    return [[pen((51.5, 62, 0, -1, 14), (51.5, 58, 0, -1, 14), (31, X + 1, -1, 0, THIN), (7.5, 66, 0, 1, 15), (35, 96.5, 1, 0, 10),
                 (59, 82, .55, -.83, 5))],
            [[(8, 57.4), (55, 57.4), (58.5, 57.4), (58.5, 62), (8, 62)]]], 60


def o():
    return [[ellipse(33, MID, 33, 37), ellipse(33, MID, 33 - T - .5, 37 - SLAB)]], 66


def f():
    s = 13
    return [stem(s, top=28, foot=(12, 14)), [pen((s + T / 2, 45, 0, -1, T), (s + T / 2, 28, 0, -1, T), (37, 1.5, 1, 0, 6), (43, 6.5, .5, 1, 5))],
            [ellipse(41.5, 11, 7.2, 7.2)], [[(1, X), (42, X), (42, X + 5), (1, X + 5)]]], 43


def A():
    w, k0 = 94, .32        # How far the thin leg runs for each unit down.
    top = 39
    thin = [(top - 1, 0), (top + 5.5, 0), (top + 5.5 - k0 * 100, 100), (top - 1 - k0 * 100, 100)]
    x = top - 1
    thick = [(x, 0), (x + 9, 0), (x + 9 + 37, 100), (x + 9 + 37 - T - 3, 100)]
    foot = lambda l, il, ir, r, sl, sr: [(l, 100), (l, 100 - SLAB), corner(l, 100 - SLAB, il, 100 - SLAB, il + sl, 86), (ir + sr, 86),
                                         corner(ir + sr, 86, ir, 100 - SLAB, r, 100 - SLAB), (r, 100)]
    return [[thin], [thick], [[(22, 63), (62, 63), (62, 63 + SLAB), (22, 63 + SLAB)]],
            [foot(-3, 7.5, 14, 25, 3, 2.5)], [foot(54, 64.5, 82.5, w, -.6, -4.2)]], w


def C():
    return [[pen((72, 33, -.3, -1, 4), (44, 1, -1, 0, THIN), (8.5, 50, 0, 1, T + 3), (46, 98.6, 1, 0, 6.5), (77, 73, .4, -1, 4))],
            [[(74, -1), (75.5, 35), (70.5, 35), (63, 8), (70, -1)]]], 78


def E():
    s, end = 12, 70
    bar = lambda y, z, r: [(s + 5, y), (r, y), (r + 2.5, z), (r - 1.5, z), corner(r - 1.5, z, r - 7, y + (z - y) * .18, r - 24, y + (z - y) * .18),
                           (s + 5, y + (z - y) * .18)]
    return [stem(s, foot=(12, 0), head=(12, 0)), [bar(0, 27, end - 5)], [bar(100, 70, end)],
            [[(s + 5, 47), (42, 47), corner(42, 47, 48, 47, 49, 35), (53, 35), (53, 64), (49, 64), corner(49, 64, 48, 47 + SLAB, 42, 47 + SLAB),
              (s + 5, 47 + SLAB)]]], end + 2


LINE = [(B, 0), (a, 2), (s, 3), (e, 2), (o, 22), (f, 2), (A, 21), (C, 0), (E, 3)]


def build(theme):
    parts, x = [], 0
    for glyph, gap in LINE:
        shapes, width = glyph()
        x += gap
        parts += [place(part, lambda px, py, x=x: (x + px, py)) for part in shapes]
        x += width
    x0, y0, x1, y1 = bounds(sum(parts, []))
    return (x0, y0, x1 - x0, y1 - y0), "".join(path(part, THEMES[theme], fill_rule="evenodd") for part in parts)
