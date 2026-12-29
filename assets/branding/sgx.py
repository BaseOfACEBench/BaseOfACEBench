"""SuperGrafx costume: big stencil letters with cut corners, over a line of thin, wide ones."""
from shapely.affinity import translate
from shapely.geometry import Polygon
from shapely.ops import unary_union

from logokit import bounds, line, path, rings

THEMES = {"light": "#0092ae", "dark": "#00a9c8"}
W, H, CUT = 112, 96, 22                # a big letter, and its corners
STEM, BAR, GAP = 39, 21, 7
L, R = STEM + GAP, W - STEM            # where the stem ends, and where the right one starts
SMALL, THIN, WIDE = 31, 8, 58          # the lower line


def B():
    return [[(0, 0), (STEM, 0), (STEM, H), (0, H)],
            [(L, 0), (W - CUT, 0), (W, CUT), (W, 37), (W - 11, 48), (W, 59), (W, H - CUT), (W - CUT, H), (L, H), (L, H - BAR),
             (R, H - BAR), (R, 58), (L, 58), (L, 38), (R, 38), (R, BAR), (L, BAR)]]


def A():
    m = W / 2
    return [[(0, CUT), (CUT, 0), (m - GAP / 2, 0), (m - GAP / 2, BAR), (STEM, BAR), (STEM, H), (0, H)],
            [(m + GAP / 2, 0), (W - CUT, 0), (W, CUT), (W, H), (R, H), (R, BAR), (m + GAP / 2, BAR)],
            [(L, 50), (R - GAP, 50), (R - GAP, 71), (L, 71)]]


def S():
    m = W / 2
    top = [(0, CUT), (CUT, 0), (W - CUT, 0), (W, CUT), (W, 33), (R, 33), (R, BAR), (STEM, BAR), (STEM, 38), (m - GAP / 2, 38),
           (m - GAP / 2, 58), (CUT, 58), (0, 58 - CUT)]
    return [top, [(W - x, H - y) for x, y in top]]


def E():
    return [[(0, 0), (W, 0), (W, BAR), (STEM, BAR), (STEM, H - BAR), (W, H - BAR), (W, H), (0, H)],
            [(L, 37), (W - 25, 37), (W - 25, 59), (L, 59)]]


def lower():
    """OF ACE. Its letters are strokes between y = 0 and SMALL."""
    t, b, m, r, w = THIN / 2, SMALL - THIN / 2, SMALL / 2, 8, WIDE - THIN / 2
    peak = Polygon([(0, SMALL), (WIDE / 2 - 5, 0), (WIDE / 2 + 5, 0), (WIDE, SMALL), (WIDE - 10, SMALL), (WIDE / 2, 7), (10, SMALL)])
    o = [line(THIN, (t, t, r), (w, t, r), (w, b, r), (t, b, r), closed=True)]
    f = [line(THIN, (WIDE - 4, t), (t, t), (t, SMALL)), line(THIN, (t, m + 1), (WIDE - 10, m + 1))]
    c = [line(THIN, (WIDE - 2, t), (t, t, r), (t, b, r), (WIDE - 2, b))]
    e = [line(THIN, (WIDE - 4, t), (t, t), (t, b), (WIDE - 4, b)), line(THIN, (t, m), (WIDE - 10, m))]
    out, x = [], 0
    for glyph, gap in ((o, 0), (f, 11), ([peak], 28), (c, 7), (e, 11)):
        x += gap
        out += [translate(part, x) for part in glyph]
        x += WIDE
    return rings(unary_union(out)), x


def build(theme):
    big = [[(x + i * (W + 9), y) for x, y in part] for i, glyph in enumerate((B, A, S, E)) for part in glyph()]
    width = 4 * W + 3 * 9
    small, length = lower()
    small = [[(x + (width - length) / 2, y + H + 12) for x, y in part] for part in small]
    x0, y0, x1, y1 = bounds(big + small)
    return (x0, y0, x1 - x0, y1 - y0), path(big + small, THEMES[theme], fill_rule="evenodd")
