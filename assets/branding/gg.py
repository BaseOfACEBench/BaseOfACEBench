"""Game Gear costume: heavy leaning capitals after three slanted ovals, in the colors of a screen."""
import math

from logokit import bounds, ellipse, path, pen, place, poly, set_line

SLANT = .163
T, H = 19.5, 20            # stem and bar weight
M0, M1 = 40, 59            # middle bar

THEMES = {"light": "#0b0b0d", "dark": "#f4f4f6"}
OVALS = "#ff1414", "#00cc99", "#0099ff"
LONG, SHORT, TILT, PITCH = 57, 19.5, math.radians(47.8), 77


def B():
    w, r = 65, 25
    i = w - T
    return [poly((0, 0), (w - 2, 0, r), (w - 2, 47, 14), (w - 8, 49), (w, 52, 14), (w, 100, r + 1), (0, 100))], \
        [poly((T, H - 2), (i - 2, H - 2, 10), (i - 2, M0, 10), (T, M0)), poly((T, M1 - 2), (i, M1 - 2, 11), (i, 102 - H, 11), (T, 102 - H))], w


def A():
    w, a, leg = 74, 26, T
    k = a / 100
    inner = lambda y: leg + k * (100 - y)
    peak = 100 - (w / 2 - leg) / k
    y0, y1 = 63, 80
    return [[(0, 100), (a, 0), (w - a, 0), (w, 100), (w - leg, 100), (w - inner(y1), y1), (inner(y1), y1), (leg, 100)]], \
        [[(w / 2, peak), (w - inner(y0), y0), (inner(y0), y0)]], w


def S():
    a, b = T / 2, 62 - T / 2
    return [pen((b - 1, 33, 0, -1, T), (31, 8.5, -1, 0, H), (a + 1, 29, 0, 1, T), (31, 50, 1, .34, H + 1), (b, 72, 0, 1, T),
                (31, 91.5, -1, 0, H), (a, 67, 0, -1, T))], [], 62


def E(bottom=True):
    w = 54
    end = [(T, 100 - H), (w, 100 - H), (w, 100), (0, 100)] if bottom else [(T, 100), (0, 100)]
    return [[(0, 0), (w, 0), (w, H), (T, H), (T, M0), (w - 3, M0), (w - 3, M1), (T, M1), *end]], [], w


def F():
    return E(bottom=False)


def O():
    return [ellipse(35, 50, 35, 51.8, .63)], [ellipse(35, 50, 35 - T - .5, 51.8 - H, .63)], 70


def C():
    return [pen((57, 37, 0, -1, T + .5), (35, 8.2, -1, 0, H), (T / 2, 50, 0, 1, T + 1), (35, 91.8, 1, 0, H), (57, 63, 0, -1, T + .5))], [], 67


LINE = [(B, 0), (A, 1), (S, 2), (E, 5), (O, 23), (F, 5), (A, 16), (C, 2), (E, 5)]


def build(theme):
    c, s = math.cos(TILT), math.sin(TILT)
    ovals = [place([ellipse(0, 0, LONG, SHORT)], lambda x, y, i=i: (i * PITCH + x * c + y * s, 50 - x * s + y * c)) for i in range(3)]
    outers, holes, _ = set_line(LINE, SLANT)
    dx = bounds(ovals[2])[2] + 20
    letters = place(outers + holes, lambda x, y: (x + dx, y))
    x0, y0, x1, y1 = bounds(sum(ovals, letters))
    body = "".join(path(oval, color) for oval, color in zip(ovals, OVALS))
    return (x0, y0, x1 - x0, y1 - y0), body + path(letters, THEMES[theme], fill_rule="evenodd")
