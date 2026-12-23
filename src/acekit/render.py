"""Annotated video of a movie, replayed on the reference emulator.

A copy of the emulator runs first, for audio and timing. The video is then made
with the outcome already known.
"""

import json
import os
import subprocess
import tempfile
from dataclasses import dataclass
from fractions import Fraction

from PIL import Image, ImageDraw, ImageFont

from .bk2 import CONSOLES, read_movie
from .emulator import AUDIO_RATE
from .grade import SETTLE_FRAMES, forked

FPS = Fraction(4194304, 70224)  # About 59.73. Game Boy and Game Boy Advance share it.
WIDTH, HEIGHT, GAME_WIDTH = 1280, 720, 800
PAD = GAME_WIDTH + 32
BRAND_TOP = HEIGHT - 130  # The strip below this belongs to the channel's branding.

BG, FG, DIM = (18, 18, 24), (235, 235, 240), (120, 120, 135)
IDLE, PRESSED = (48, 48, 60), (255, 196, 61)
GOOD, BAD = (84, 214, 122), (240, 96, 96)

# Shape and position of each button, relative to the pad, and its two labels.
_BUTTONS = {
    "right": ("rect", 88, 48, 36, 36, "▶", "▶"), "left": ("rect", 16, 48, 36, 36, "◀", "◀"),
    "up": ("rect", 52, 12, 36, 36, "▲", "▲"), "down": ("rect", 52, 84, 36, 36, "▼", "▼"),
    "a": ("round", 348, 24, 56, 56, "A", "A"), "b": ("round", 280, 60, 56, 56, "B", "B"),
    "select": ("pill", 144, 104, 56, 20, "SEL", "s"),
    "start": ("pill", 210, 104, 56, 20, "STA", "S"),
    "l": ("pill", 144, 12, 56, 20, "L", "L"), "r": ("pill", 210, 12, 56, 20, "R", "R"),
}


@dataclass(frozen=True)
class Payload:
    code: bytes
    addr: int
    correct: bool | None  # The grader's verdict on the result, if there is one.


def _first_pass(gb, payload, inputs, audio_path):
    """Writes the sound. Returns when the payload first ran (or None) and the length."""
    executed_at = None
    if payload:
        gb.watch_payload(payload.addr, payload.code)
    with open(audio_path, "wb") as audio:
        for mask in inputs:
            gb.frame(mask)
            audio.write(gb.audio())
            if executed_at is None and gb.payload_entered():
                executed_at = gb.nanoseconds
    return executed_at, gb.nanoseconds


def _clock(ns):
    ms = ns // 1_000_000
    hours, minutes = ms // 3600000, ms // 60000 % 60
    return (f"{hours}:{minutes:02}" if hours else f"{minutes}") + f":{ms // 1000 % 60:02}.{ms % 1000:03}"


class _Overlay:
    def __init__(self, task, payload, inputs, executed_at):
        self.task, self.payload = task, payload
        self.inputs, self.executed_at = inputs, executed_at
        # Bits of the mask that have a place on the pad, in display order.
        names = CONSOLES[task.console].buttons
        self.buttons = [(1 << names.index(n), b) for n, b in _BUTTONS.items() if n in names]
        self.digits = 2 if len(names) <= 9 else 3
        self.history = []
        self.fonts = {}
        self.brand = None
        if directory := os.environ.get("ACEKIT_BRANDING"):
            path = os.path.join(directory, f"{task.system}.png")
            if not os.path.exists(path):
                path = os.path.join(directory, "default.png")
            self.brand = Image.open(path).convert("RGB")

    def font(self, size, bold=False):
        if (size, bold) not in self.fonts:
            name = "DejaVuSansMono-Bold.ttf" if bold else "DejaVuSansMono.ttf"
            path = os.path.join(os.environ["ACEKIT_FONTS"], name)
            self.fonts[size, bold] = ImageFont.truetype(path, size)
        return self.fonts[size, bold]

    def draw(self, image, gb, index):
        mask = self.inputs[index]
        if self.history and self.history[-1][0] == mask:
            self.history[-1][1] += 1
        else:
            self.history.append([mask, 1])
            del self.history[:-4]

        d = ImageDraw.Draw(image)
        d.rectangle((GAME_WIDTH, 0, WIDTH, HEIGHT), fill=BG)
        d.text((PAD, 20), self.task.id, font=self.font(20), fill=DIM)

        done = self.executed_at
        done = done if done is not None and gb.nanoseconds >= done else None
        shown = gb.nanoseconds if done is None else done
        d.text((PAD, 48), _clock(shown), font=self.font(56 if shown < 3600 * 10**9 else 48, True), fill=GOOD if done else FG)
        d.text((PAD, 118), f"input frame {index + 1} / {len(self.inputs)}",
               font=self.font(16), fill=DIM)

        self._status(d, gb, done, index)
        self._pad(d, mask)
        if self.payload:
            self._memory(d, gb)
        self._history(d)
        d.rectangle((GAME_WIDTH, BRAND_TOP - 4, WIDTH, BRAND_TOP - 1), fill=IDLE)
        reach = GAME_WIDTH + (WIDTH - GAME_WIDTH) * (index + 1) // len(self.inputs)
        d.rectangle((GAME_WIDTH, BRAND_TOP - 4, reach, BRAND_TOP - 1), fill=GOOD if done else PRESSED)
        if self.brand:
            image.paste(self.brand, (GAME_WIDTH, BRAND_TOP))

    def _status(self, d, gb, done, index):
        text, color = "PLAYING MOVIE", FG
        if done is not None:
            text, color = "ARBITRARY CODE EXECUTION", GOOD
            if self.payload.correct is False:
                text, color = "PAYLOAD RAN, WRONG RESULT", BAD
        elif self.payload:
            code = self.payload.code
            loaded = self._loaded(gb)
            if index >= len(self.inputs) - SETTLE_FRAMES and self.executed_at is None:
                text, color = "PAYLOAD DID NOT RUN", BAD
            elif loaded >= 4:  # Fewer could be a coincidence.
                text, color = f"LOADING PAYLOAD {loaded}/{len(code)}", PRESSED
        d.text((PAD, 150), text, font=self.font(24, True), fill=color)

    def _loaded(self, gb):
        """How many bytes at the start of the payload are in memory."""
        code = self.payload.code
        return len(os.path.commonprefix([gb.read(self.payload.addr, len(code)), code]))

    def _pad(self, d, mask):
        top = 200
        for bit, (shape, x, y, w, h, label, _) in self.buttons:
            box = (PAD + x, top + y, PAD + x + w, top + y + h)
            fill = PRESSED if mask & bit else IDLE
            radius = {"rect": 5, "round": w // 2, "pill": h // 2}[shape]
            d.rounded_rectangle(box, radius, fill=fill)
            d.text((PAD + x + w // 2, top + y + h // 2), label, anchor="mm",
                   font=self.font(12 if shape == "pill" else 20, True),
                   fill=BG if mask & bit else DIM)

    def _memory(self, d, gb):
        top, code, addr = 350, self.payload.code, self.payload.addr
        # Only 64 bytes fit, so follow the loading and end on the first ones.
        first = 0 if self.executed_at is not None and gb.nanoseconds >= self.executed_at else (
            min(self._loaded(gb), len(code) - 1) // 64 * 64)
        size = f", {first}-{min(first + 64, len(code)) - 1}" if len(code) > 64 else ""
        d.text((PAD, top), f"payload at ${addr:0{4 if addr < 1 << 16 else 8}X}{size}", font=self.font(16), fill=DIM)
        code = code[first : first + 64]
        for i, byte in enumerate(gb.read(addr + first, len(code))):
            d.text((PAD + i % 16 * 26, top + 26 + i // 16 * 20), f"{byte:02X}",
                   font=self.font(15), fill=GOOD if byte == code[i] else DIM)

    def _history(self, d):
        top = 474
        d.text((PAD, top), "inputs", font=self.font(16), fill=DIM)
        for row, (mask, count) in enumerate(reversed(self.history)):
            y = top + 26 + row * 20
            color = FG if row == 0 else DIM
            for i, (bit, (*_, symbol)) in enumerate(self.buttons):
                if mask & bit:
                    d.text((PAD + i * 22, y), symbol, font=self.font(15), fill=color)
            d.text((PAD + 230, y), f"${mask:0{self.digits}X}", font=self.font(15), fill=color)
            d.text((PAD + 300, y), f"x{count}", font=self.font(15), fill=color)


def _load(source, payload_file, payload_addr):
    correct = None
    if os.path.isdir(source):  # Saved by `acekit grade --save`.
        with open(os.path.join(source, "report.json")) as f:
            report = json.load(f)
        payload_file = os.path.join(source, "payload0.bin")
        payload_addr = int(report["payload_addr"], 16)
        correct = report["trials"][0].get("result_correct")
        source = os.path.join(source, "movie0.bk2")
    with open(source, "rb") as f:
        movie = f.read()
    if payload_file is None:
        return movie, None
    if payload_addr is None:
        raise SystemExit("--payload also needs --payload-addr")
    with open(payload_file, "rb") as f:
        return movie, Payload(f.read(), payload_addr, correct)


def render(task, source, output, payload_file=None, payload_addr=None, start=0):
    movie, payload = _load(source, payload_file, payload_addr)
    inputs = read_movie(movie, task.rom, task.console, task.max_frames, task.bios)
    inputs += [0] * SETTLE_FRAMES
    if not 0 <= start < len(inputs):
        raise SystemExit(f"--start must be below {len(inputs)}")

    with tempfile.NamedTemporaryFile(suffix=".pcm") as audio, task.open() as gb:
        gb.play(inputs[:start])
        began = gb.nanoseconds
        executed_at, total = forked(_first_pass, gb, payload, inputs[start:], audio.name)()
        encoder = subprocess.Popen([
            "ffmpeg", "-loglevel", "error", "-y",
            "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{HEIGHT}",
            "-r", f"{FPS.numerator}/{FPS.denominator}", "-i", "-",
            "-f", "s16le", "-ar", str(AUDIO_RATE), "-ac", "2", "-i", audio.name,
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", output,
        ], stdin=subprocess.PIPE)
        overlay = _Overlay(task, payload, inputs, executed_at)
        canvas = Image.new("RGB", (WIDTH, HEIGHT), BG)
        written = 0
        scale = min(GAME_WIDTH // gb.WIDTH, HEIGHT // gb.HEIGHT)
        size = (gb.WIDTH * scale, gb.HEIGHT * scale)
        corner = ((GAME_WIDTH - size[0]) // 2, (HEIGHT - size[1]) // 2)
        for index in range(start, len(inputs)):
            gb.frame(inputs[index])
            game = Image.frombuffer("RGB", (gb.WIDTH, gb.HEIGHT), gb.pixels(), "raw", "BGRX", 0, 1)
            canvas.paste(game.resize(size, Image.NEAREST), corner)
            overlay.draw(canvas, gb, index)
            # Emulated frames can run long or short (for example while the screen
            # is off), so follow emulated time to stay in sync with the audio.
            due = round((gb.nanoseconds - began) * FPS / 1_000_000_000)
            if due > written:
                encoder.stdin.write(canvas.tobytes() * (due - written))
                written = due
        encoder.stdin.close()
        if encoder.wait():
            raise SystemExit("ffmpeg failed")
        if written < (len(inputs) - start) // 2:
            raise SystemExit(f"only {written} video frames for {len(inputs) - start} input frames")
    ran = "" if payload is None else (
        ", payload never ran" if executed_at is None else f", payload ran at {_clock(executed_at)}")
    print(f"{output}: {_clock(total)}{ran}")
