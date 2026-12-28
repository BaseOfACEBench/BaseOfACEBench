"""WonderSwan Color costume: the WonderSwan's swirl and letters, then ACE brushed in three bright colors.

The brushed letters lean and swell, with round ends, unlike the round ones of the Game Boy Color.
"""
from logokit import bounds, corner, d, num, path, place, set_line
from wonderswan import BASE_OF, GUTTER, SLANT, SWIRL, emblem

THEMES = {
    # letters, swirl, then A C E: sky, sun, rose
    "light": ("#17171a", "#e60012", ("#009fe8", "#f5b800", "#ee4f9b")),
    "dark": ("#f5f5f7", "#ff1f2d", ("#1fb0f5", "#ffd02e", "#ff66ad")),
}

# Each letter is a few strokes: a center line, and how thick it is.


def A():
    return [([(-4, 88), (16, 78, 36, 42, 50, 12)], 20), ([(54, 13), (60, 40, 68, 66, 77, 86)], 27),
            ([(22, 70), (66, 70)], 14)], 84


def C():
    return [([(66, 29), (62, 14, 50, 10, 40, 13), (20, 18, 9, 38, 11, 58), (13, 80, 28, 90, 42, 87),
              (52, 85, 59, 80, 65, 72)], 29)], 70


def E():
    return [([(62, 17), (50, 10, 22, 10, 19, 27), (17, 41, 30, 47, 44, 47)], 24),
            ([(44, 47), (24, 47, 10, 56, 11, 70), (13, 91, 44, 92, 62, 78)], 27)], 66


def build(theme):
    ink, red, colors = THEMES[theme]
    body, width = emblem(red)
    outers, holes, x = set_line(BASE_OF, SLANT)
    dx = width + GUTTER
    body += path(place(outers + holes, lambda px, py: (px + dx, py)), ink, fill_rule="evenodd")
    x += dx + 38
    right = 0
    for glyph, color in zip((A, C, E), colors):
        strokes, advance = glyph()
        for line, thick in strokes:
            line = place([line], lambda px, py: (x + px * 1.12 + SLANT * (100 - py), 50 + (py - 50) * 1.1))
            right = max(right, bounds(line)[2] + thick / 2)
            shape = d(line).replace("Z", "")  # d() closes every contour.
            body += (f'<path fill="none" stroke="{color}" stroke-width="{num(thick)}" stroke-linecap="round" '
                     f'stroke-linejoin="round" d="{shape}"/>\n')
        x += advance * 1.12 + 19
    return (0, 50 - SWIRL / 2, right, SWIRL), body
