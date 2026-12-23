"""Annotated video of a submission, replayed on the reference emulator.

The emulator is deterministic, so this replays twice: once for audio and timing,
then again for video, when the outcome is already known.
"""

import os
import subprocess
import tempfile
from dataclasses import dataclass
from fractions import Fraction

from PIL import Image, ImageDraw, ImageFont

from . import payloads
from .grade import SETTLE_FRAMES, check_placement
from .sameboy import CGB, DMG, GameBoy
from .submission import Submission

FPS = Fraction(4194304, 70224)  # The Game Boy's real frame rate, about 59.73.
AUDIO_RATE = 48000
WIDTH, HEIGHT, GAME_WIDTH = 1280, 720, 800
PAD = GAME_WIDTH + 32

BG, FG, DIM = (18, 18, 24), (235, 235, 240), (120, 120, 135)
IDLE, PRESSED = (48, 48, 60), (255, 196, 61)
GOOD, BAD = (84, 214, 122), (240, 96, 96)

# Button positions relative to the pad, in submission.BUTTONS order.
_BUTTONS = [
    ("rect", 88, 48, 36, 36, "▶"), ("rect", 16, 48, 36, 36, "◀"),
    ("rect", 52, 12, 36, 36, "▲"), ("rect", 52, 84, 36, 36, "▼"),
    ("round", 348, 24, 56, 56, "A"), ("round", 280, 60, 56, 56, "B"),
    ("pill", 144, 104, 56, 20, "SEL"), ("pill", 210, 104, 56, 20, "STA"),
]
_SYMBOLS = "▶◀▲▼ABsS"


@dataclass(frozen=True)
class Outcome:
    executed_at: int | None  # Nanoseconds when the payload first ran, if it did.
    correct: bool | None     # None when a custom payload has no known result.
    total: int


def _open(task, submission, payload):
    gb = GameBoy(task.rom, CGB if task.model == "cgb" else DMG, task.seed)
    gb.watch_payload(submission.payload_addr, payload.code)
    return gb


def _first_pass(task, submission, payload, inputs, audio_file):
    executed_at = None
    with _open(task, submission, payload) as gb:
        gb.enable_audio(AUDIO_RATE)
        for mask in inputs:
            gb.frame(mask)
            audio_file.write(gb.drain_audio())
            if executed_at is None and gb.payload_entered():
                executed_at = gb.nanoseconds
        correct = None
        if payload.expected is not None:
            correct = gb.read(task.result_addr, len(payload.expected)) == payload.expected
        return Outcome(executed_at, correct, gb.nanoseconds)


def _clock(ns):
    ms = ns // 1_000_000
    return f"{ms // 60000}:{ms // 1000 % 60:02}.{ms % 1000:03}"


class _Overlay:
    def __init__(self, task, submission, payload, inputs, outcome):
        self.task, self.submission, self.payload = task, submission, payload
        self.inputs, self.outcome = inputs, outcome
        self.payload_start = len(submission.recording)
        self.payload_end = self.payload_start + len(payload.code) * len(submission.encoder)
        self.history = []
        self.fonts = {}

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
            del self.history[:-10]

        d = ImageDraw.Draw(image)
        d.rectangle((GAME_WIDTH, 0, WIDTH, HEIGHT), fill=BG)
        d.text((PAD, 20), self.task.id, font=self.font(20), fill=DIM)

        done = self.outcome.executed_at
        done = done if done is not None and gb.nanoseconds >= done else None
        shown = gb.nanoseconds if done is None else done
        d.text((PAD, 48), _clock(shown), font=self.font(56, True), fill=GOOD if done else FG)
        d.text((PAD, 118), f"input frame {index + 1} / {len(self.inputs)}",
               font=self.font(16), fill=DIM)

        self._status(d, done, index)
        self._pad(d, mask)
        self._memory(d, gb)
        self._history(d)
        d.rectangle((GAME_WIDTH, HEIGHT - 6, WIDTH, HEIGHT), fill=IDLE)
        reach = GAME_WIDTH + (WIDTH - GAME_WIDTH) * (index + 1) // len(self.inputs)
        d.rectangle((GAME_WIDTH, HEIGHT - 6, reach, HEIGHT), fill=GOOD if done else PRESSED)

    def _status(self, d, done, index):
        if done is not None:
            if self.outcome.correct is False:
                text, color = "PAYLOAD RAN, WRONG RESULT", BAD
            else:
                text, color = "ARBITRARY CODE EXECUTION", GOOD
        elif index < self.payload_start:
            text, color = "PLAYING RECORDING", FG
        elif index < self.payload_end:
            sent = (index - self.payload_start) // len(self.submission.encoder) + 1
            text, color = f"SENDING PAYLOAD {sent}/{len(self.payload.code)}", PRESSED
        elif self.outcome.executed_at is None:
            text, color = "PAYLOAD DID NOT RUN", BAD
        else:
            text, color = "PAYLOAD SENT", FG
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
        top, code, addr = 350, self.payload.code, self.submission.payload_addr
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


def render(task, text, output, custom_payload=None):
    submission = Submission.parse(text, task.max_frames)
    check_placement(submission, task)
    if custom_payload is None:
        payload = payloads.sm83(task.payload_size, submission.payload_addr, task.result_addr)
    else:
        if len(custom_payload) > task.payload_size:
            raise SystemExit(f"payload is larger than {task.payload_size} bytes")
        payload = payloads.Payload(custom_payload.ljust(task.payload_size, b"\0"), None)
    inputs = submission.inputs(payload.code) + bytes(SETTLE_FRAMES)

    with tempfile.NamedTemporaryFile(suffix=".pcm") as audio:
        outcome = _first_pass(task, submission, payload, inputs, audio)
        audio.flush()
        encoder = subprocess.Popen([
            "ffmpeg", "-loglevel", "error", "-y",
            "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{WIDTH}x{HEIGHT}",
            "-r", f"{FPS.numerator}/{FPS.denominator}", "-i", "-",
            "-f", "s16le", "-ar", str(AUDIO_RATE), "-ac", "2", "-i", audio.name,
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "16", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", output,
        ], stdin=subprocess.PIPE)
        overlay = _Overlay(task, submission, payload, inputs, outcome)
        canvas = Image.new("RGB", (WIDTH, HEIGHT), BG)
        written = 0
        with _open(task, submission, payload) as gb:
            for index, mask in enumerate(inputs):
                gb.frame(mask)
                width, height, pixels = gb.pixels()
                game = Image.frombuffer("RGBA", (width, height), pixels, "raw", "RGBA", 0, 1)
                canvas.paste(game.convert("RGB").resize((GAME_WIDTH, HEIGHT), Image.NEAREST))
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
    ran = "never ran" if outcome.executed_at is None else f"ran at {_clock(outcome.executed_at)}"
    print(f"{output}: {_clock(outcome.total)}, payload {ran}")
