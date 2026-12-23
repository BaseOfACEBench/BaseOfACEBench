"""The side panel's logic, without an emulator. Needs Pillow and the fonts."""

from types import SimpleNamespace

from PIL import Image

from acekit import render
from acekit.bk2 import ACE_START, PAYLOAD_ENTRY

CODE = bytes([1, 0, 2, 0] * 32)  # 128 bytes. Half are zero, like empty memory.
EMPTY = bytes(128)


class Machine:
    nanoseconds = 0
    memory = EMPTY

    def read(self, addr, length):
        return self.memory[:length]


def overlay(subtitles):
    task = SimpleNamespace(id="x", title="Some Game", system="gba", console="AGB", region="USA", revision=None)
    return render._Overlay(task, render.Payload(CODE, 0, None), [0] * 5000, subtitles, "Someone", 0, None)


def texts(panel, index, memory=EMPTY, before=EMPTY):
    """What the panel says on a frame."""
    machine, said = Machine(), []
    machine.memory = memory
    real = render.ImageDraw.Draw

    def spy(image):
        d = real(image)
        write = d.text
        d.text = lambda xy, text, **kw: (said.append(text), write(xy, text, **kw))
        return d

    render.ImageDraw.Draw = spy
    try:
        panel.draw(Image.new("RGB", (render.WIDTH * render.SCALE, render.HEIGHT * render.SCALE)), machine, index, before)
    finally:
        render.ImageDraw.Draw = real
    return said


o = overlay([(50, 20, "Early detour"), (100, 10, ACE_START), (150, 20, "Buying potions"),
             (300, 20, "Selling potions"), (1000, 200, PAYLOAD_ENTRY)])
for index, status in ((0, "Playing the game"), (50, "Early detour"), (70, "Playing the game"),
                      (100, "Setting up the exploit"), (149, "Setting up the exploit"),
                      (150, "Buying potions"), (299, "Buying potions"), (300, "Selling potions"),
                      (999, "Selling potions"), (1000, "Entering the payload"),
                      (1319, "Entering the payload"), (1320, "Selling potions")):
    said = texts(o, index)
    assert status in said, (index, status, said)
    # The payload view only shows while the payload goes in.
    assert ("Payload in memory" in said) == (1000 <= index < 1320), index

# Bytes count in any order. Those that were right all along don't, until all before them are.
backwards = EMPTY[:64] + CODE[64:]
assert sum(o._arrived(EMPTY, EMPTY)) == 0
assert sum(o._arrived(CODE[:10] + EMPTY[10:], EMPTY)) == 10
assert sum(o._arrived(backwards, EMPTY)) == 32
assert all(o._arrived(CODE, EMPTY))
assert "32 / 128 bytes" in texts(o, 1100, backwards)
assert "01" in texts(o, 1100, backwards), "should show the half that is being filled"

# Once it has run, the view keeps showing the payload, even if its memory is reused.
o.executed_at = 0
said = texts(o, 1100, EMPTY)
assert "The payload that ran" in said and said.count("01") == 16, said
o.executed_at = None

# Messages that don't fit on one line wrap instead of shrinking.
for message in ("Jacking out with the cubes still alive", "Prism + VarSwrd: one swing hits him six times",
                "The debris frees the wrong slots: cubes survive"):
    size, lines = overlay([])._status_lines(message)
    assert size >= 22 and len(lines) == 2, (size, lines)
assert overlay([])._status_lines("Playing the game") == (26, ["Playing the game"])

# A message of any length fits.
for message in ("word " * 40, "x" * 200):
    size, lines = overlay([])._status_lines(message.strip())
    assert len(lines) <= 2 and size >= 16, lines
print("ok")
