"""Master System costume: heavy red capitals on white graph paper, like the console's boxes.

The filled squares are 0xACE as in the avatar: three frames of four buttons. The letters are four squares high.
"""
from logokit import bounds, num, path, place, poly, set_line

CELL = 25                  # The paper's squares.
T, H = 27, 21              # stem and bar weight
M0, M1 = 39.5, 59.5        # middle bar
R, RI = 24, 6              # outer and inner corners
W = 84

THEMES = {
    # paper, lines, edge, letters, squares
    "light": ("#ffffff", "#b9cbe0", "#17171c", "#e2101f", "#17171c"),
    "dark": ("#f4f5f8", "#b4c6dc", "#f4f5f8", "#e2101f", "#17171c"),
}


def B():
    i = W - T
    return [poly((0, 0), (W - 3, 0, R), (W - 3, 46, 9), (W - 10, 50), (W, 54, 9), (W, 100, R), (0, 100))], \
        [poly((T, H), (i - 3, H, RI), (i - 3, M0, RI), (T, M0)), poly((T, M1), (i, M1, RI), (i, 100 - H, RI), (T, 100 - H))], W


def A():
    w, top, leg = 102, 32, 30
    k = (w - top) / 2 / 100       # The run of a side for each unit down.
    y0, y1 = 60, 80               # bar
    inner = lambda y: (leg + k * (100 - y), w - leg - k * (100 - y))
    peak = 60 - (inner(60)[1] - inner(60)[0]) / (2 * k)
    return [poly((0, 100), (k * 100, 0), (w - k * 100, 0), (w, 100), (w - leg, 100), (inner(y1)[1] , y1),
                 (inner(y1)[0], y1), (leg, 100))], \
        [poly((inner(y0)[0], y0), (w / 2, peak), (inner(y0)[1], y0))], w


def S():
    i = W - T
    return [poly((0, 0, R), (W - 4, 0), (W - 4, H), (T, H, RI), (T, M0, RI), (W, M0, R), (W, 100, R), (3, 100), (3, 100 - H),
                 (i, 100 - H, RI), (i, M1, RI), (0, M1, R))], [], W


def E(bottom=True):
    w = 74
    end = [(T, 100 - H), (w, 100 - H), (w, 100), (0, 100)] if bottom else [(T, 100), (0, 100)]
    return [poly((0, 0), (w, 0), (w, H), (T, H), (T, M0), (w - 6, M0), (w - 6, M1), (T, M1), *end)], [], w


def F():
    return E(bottom=False)


def O():
    w = 92
    return [poly((0, 0, 32), (w, 0, 32), (w, 100, 32), (0, 100, 32))], \
        [poly((T, H, 12), (w - T, H, 12), (w - T, 100 - H, 12), (T, 100 - H, 12))], w


def C():
    w = 84
    return [poly((0, 0, 32), (w, 0), (w, H), (T, H, 12), (T, 100 - H, 12), (w, 100 - H), (w, 100), (0, 100, 32))], [], w


LINE = [(B, 0), (A, 3), (S, 5), (E, 10), (O, 34), (F, 10), (A, 30), (C, 6), (E, 10)]


def square(column, row):
    """One of the paper's squares, filled up to its lines."""
    x0, y0, x1, y1 = column * CELL + 2, row * CELL + 2, (column + 1) * CELL - 2, (row + 1) * CELL - 2
    return [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]


def build(theme):
    paper, lines, edge, ink, dark = THEMES[theme]
    outers, holes, _ = set_line(LINE)
    x0, _, x1, _ = bounds(outers)
    left = 5 * CELL                       # One empty square, the pattern, and another one.
    # Whole squares, with the letters in the middle of what is left.
    width = -(-(left + x1 - x0 + CELL) // CELL) * CELL
    dx = left + (width - CELL - left - (x1 - x0)) / 2 - x0
    height = 6 * CELL
    body = path([[(0, 0), (width, 0), (width, height), (0, height)]], paper)
    grid = "".join(f"M{num(x)} 0V{height}" for x in range(CELL, int(width), CELL))
    grid += "".join(f"M0 {y}H{num(width)}" for y in range(CELL, height, CELL))
    body += f'<path fill="none" stroke="{lines}" stroke-width="2" d="{grid}"/>\n'
    for color, on in ((dark, 1), (lines, 0)):
        body += path([square(column, 4 - bit) for column, digit in enumerate((0xA, 0xC, 0xE), 1) for bit in range(4)
                      if digit >> bit & 1 == on], color)
    letters = place(outers + holes, lambda x, y: (x + dx, y + CELL))
    # A rim of paper keeps the lines away from the letters.
    body += path(letters, paper, fill_rule="evenodd", stroke=paper, stroke_width=9, stroke_linejoin="round")
    body += path(letters, ink, fill_rule="evenodd")
    m = 4
    body += (f'<rect x="{-m / 2}" y="{-m / 2}" width="{num(width + m)}" height="{height + m}" fill="none" '
             f'stroke="{edge}" stroke-width="{m}"/>\n')
    return (-m, -m, width + 2 * m, height + 2 * m), body
