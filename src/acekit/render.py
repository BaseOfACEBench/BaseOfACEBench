"""Annotated video of a movie, replayed on the reference emulator.

The emulator is deterministic, so this replays twice: once for audio and timing,
then again for video, when the outcome is already known.
"""

import json
import os
import subprocess
import tempfile
from dataclasses import dataclass
from fractions import Fraction

from PIL import Image, ImageDraw, ImageFont

from .bk2 import read_movie
from .grade import SETTLE_FRAMES
from .sameboy import AUDIO_RATE, GameBoy
from .sameboy import HEIGHT as GB_HEIGHT
from .sameboy import WIDTH as GB_WIDTH

FPS = Fraction(4194304, 70224)  # The Game Boy's real frame rate, about 59.73.
WIDTH, HEIGHT, GAME_WIDTH = 1280, 720, 800
PAD = GAME_WIDTH + 32
BRAND_TOP = HEIGHT - 130  # The strip below this belongs to the channel's branding.

BG, FG, DIM = (18, 18, 24), (235, 235, 240), (120, 120, 135)
IDLE, PRESSED = (48, 48, 60), (255, 196, 61)
GOOD, BAD = (84, 214, 122), (240, 96, 96)

# Button positions relative to the pad, in bk2.BUTTONS order.
_BUTTONS = [
    ("rect", 88, 48, 36, 36, "▶"), ("rect", 16, 48, 36, 36, "◀"),
    ("rect", 52, 12, 36, 36, "▲"), ("rect", 52, 84, 36, 36, "▼"),
    ("round", 348, 24, 56, 56, "A"), ("round", 280, 60, 56, 56, "B"),
    ("pill", 144, 104, 56, 20, "SEL"), ("pill", 210, 104, 56, 20, "STA"),
]
_SYMBOLS = "▶◀▲▼ABsS"


@dataclass(frozen=True)
class Payload:
    code: bytes
    addr: int
    correct: bool | None  # The grader's verdict on the result, if there is one.


def _open(task, payload):
    gb = GameBoy(task.rom, task.console)
    if payload:
        gb.watch_payload(payload.addr, payload.code)
    return gb


def _first_pass(task, payload, inputs, audio_file):
    """Writes the sound. Returns when the payload first ran (or None) and the length."""
    executed_at = None
    with _open(task, payload) as gb:
        for mask in inputs:
            gb.frame(mask)
            audio_file.write(gb.audio())
            if executed_at is None and gb.payload_entered():
                executed_at = gb.nanoseconds
        return executed_at, gb.nanoseconds


def _clock(ns):
    ms = ns // 1_000_000
    return f"{ms // 60000}:{ms // 1000 % 60:02}.{ms % 1000:03}"


class _Overlay:
    def __init__(self, task, payload, inputs, executed_at):
        self.task, self.payload = task, payload
        self.inputs, self.executed_at = inputs, executed_at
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
        d.text((PAD, 48), _clock(shown), font=self.font(56, True), fill=GOOD if done else FG)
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
            loaded = len(os.path.commonprefix([gb.read(self.payload.addr, len(code)), code]))
            if index >= len(self.inputs) - SETTLE_FRAMES and self.executed_at is None:
                text, color = "PAYLOAD DID NOT RUN", BAD
            elif loaded >= 4:  # Fewer could be a coincidence.
                text, color = f"LOADING PAYLOAD {loaded}/{len(code)}", PRESSED
        d.text((PAD, 150), text, font=self.font(24, True), fill=color)

    def _pad(self, d, mask):
        top = 200
        for i, (shape, x, y, w, h, label) in enumerate(_BUTTONS):
            box = (PAD + x, top + y, PAD + x + w, top + y + h)
            fill = PRESSED if mask >> i & 1 else IDLE
            radius = {"rect": 5, "round": w // 2, "pill": h // 2}[shape]
            d.rounded_rectangle(box, radius, fill=fill)
            d.text((PAD + x + w // 2, top + y + h // 2), label, anchor="mm",
                   font=self.font(12 if shape == "pill" else 20, True),
                   fill=BG if mask >> i & 1 else DIM)

    def _memory(self, d, gb):
        top, code, addr = 350, self.payload.code, self.payload.addr
        d.text((PAD, top), f"payload at ${addr:04X}", font=self.font(16), fill=DIM)
        memory = gb.read(addr, len(code))
        for i, byte in enumerate(memory[:64]):
            d.text((PAD + i % 16 * 26, top + 26 + i // 16 * 20), f"{byte:02X}",
                   font=self.font(15), fill=GOOD if byte == code[i] else DIM)

    def _history(self, d):
        top = 474
        d.text((PAD, top), "inputs", font=self.font(16), fill=DIM)
        for row, (mask, count) in enumerate(reversed(self.history)):
            y = top + 26 + row * 20
            color = FG if row == 0 else DIM
            for i, symbol in enumerate(_SYMBOLS):
                if mask >> i & 1:
                    d.text((PAD + i * 22, y), symbol, font=self.font(15), fill=color)
            d.text((PAD + 200, y), f"${mask:02X}", font=self.font(15), fill=color)
            d.text((PAD + 270, y), f"x{count}", font=self.font(15), fill=color)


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


def render(task, source, output, payload_file=None, payload_addr=None):
    movie, payload = _load(source, payload_file, payload_addr)
    inputs = read_movie(movie, task.rom, task.console, task.max_frames) + [0] * SETTLE_FRAMES

    with tempfile.NamedTemporaryFile(suffix=".pcm") as audio:
        executed_at, total = _first_pass(task, payload, inputs, audio)
        audio.flush()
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
        with _open(task, payload) as gb:
            for index, mask in enumerate(inputs):
                gb.frame(mask)
                game = Image.frombuffer("RGB", (GB_WIDTH, GB_HEIGHT), gb.pixels(), "raw", "BGRX", 0, 1)
                canvas.paste(game.resize((GAME_WIDTH, HEIGHT), Image.NEAREST))
                overlay.draw(canvas, gb, index)
                # Emulated frames can run long or short (for example while the screen
                # is off), so follow emulated time to stay in sync with the audio.
                due = round(gb.nanoseconds * FPS / 1_000_000_000)
                if due > written:
                    encoder.stdin.write(canvas.tobytes() * (due - written))
                    written = due
        encoder.stdin.close()
        if encoder.wait():
            raise SystemExit("ffmpeg failed")
        if written < len(inputs) // 2:
            raise SystemExit(f"only {written} video frames for {len(inputs)} input frames")
    ran = "" if payload is None else (
        ", payload never ran" if executed_at is None else f", payload ran at {_clock(executed_at)}")
    print(f"{output}: {_clock(total)}{ran}")
