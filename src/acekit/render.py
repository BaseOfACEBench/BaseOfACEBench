"""Annotated video of a movie, replayed on the reference emulator.

Drawing is slower than emulating. So one process plays the movie once, writing the
sound, and at regular points forks a copy of itself that draws the next segment.
"""

import json
import math
import os
import subprocess
import tempfile
from dataclasses import dataclass, replace

from PIL import Image, ImageDraw, ImageFont

from .bk2 import ACE_START, CONSOLES, PAYLOAD_ENTRY, read_movie, read_subtitles
from .emulator import AUDIO_RATE
from .grade import SETTLE_FRAMES, _shared_frames, forked
from .video import PLATFORMS

# Everything is laid out for 720p and drawn larger. Video keeps color at half
# resolution, so small pixels would blur into each other.
SCALE = 2
WIDTH, HEIGHT, GAME_WIDTH = 1280, 720, 800
PAD = GAME_WIDTH + 32
PANEL = WIDTH - PAD - 32  # Usable width.
LOWER = 452  # Where the recent inputs or the payload go.
HISTORY = 4
GRACE = 120  # Frames the payload may take to run after the last of it went in.
LINGER = 5 * 10**9  # How long the payload stays on screen after it runs.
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
# Consoles whose buttons are elsewhere.
_LAYOUTS = {
    "genesis": {
        **{n: _BUTTONS[n] for n in ("right", "left", "up", "down")},
        "a": ("round", 236, 68, 52, 52, "A", "A"), "b": ("round", 300, 52, 52, 52, "B", "B"),
        "c": ("round", 364, 36, 52, 52, "C", "C"), "start": ("pill", 270, 12, 64, 20, "START", "S"),
    },
}


@dataclass(frozen=True)
class Payload:
    code: bytes
    addr: int
    correct: bool | None  # The grader's verdict on the result, if there is one.


def _clock(ns):
    ms = ns // 1_000_000
    hours, minutes = ms // 3600000, ms // 60000 % 60
    return (f"{hours}:{minutes:02}" if hours else f"{minutes}") + f":{ms // 1000 % 60:02}.{ms % 1000:03}"


def _history(inputs):
    """The last few distinct inputs as [mask, count], oldest first."""
    history = []
    for mask in reversed(inputs):
        if history and history[0][0] == mask:
            history[0][1] += 1
        elif len(history) == HISTORY:
            break
        else:
            history.insert(0, [mask, 1])
    return history


class _Draw:
    """ImageDraw, in 720p units. Fonts must already be scaled."""

    def __init__(self, image):
        self.d = ImageDraw.Draw(image)

    @staticmethod
    def _box(box):  # The last pixel is included.
        return (box[0] * SCALE, box[1] * SCALE, (box[2] + 1) * SCALE - 1, (box[3] + 1) * SCALE - 1)

    def text(self, xy, text, **options):
        self.d.text((xy[0] * SCALE, xy[1] * SCALE), text, **options)

    def rectangle(self, box, **options):
        self.d.rectangle(self._box(box), **options)

    def rounded_rectangle(self, box, radius, **options):
        self.d.rounded_rectangle(self._box(box), radius * SCALE, **options)


class _Overlay:
    """The side panel: what game this is, the time, and what is happening."""

    def __init__(self, task, payload, inputs, subtitles, by, start, executed_at):
        self.task, self.payload, self.subtitles = task, payload, subtitles
        self.marks = _marks(subtitles)
        self.inputs, self.executed_at = inputs, executed_at
        # Bits of the mask that have a place on the pad, in display order.
        names = CONSOLES[task.console].buttons
        self.buttons = [(1 << names.index(n), b) for n, b in _LAYOUTS.get(task.system, _BUTTONS).items()
                        if n in names]
        self.history = _history(inputs[:start])
        self.fonts, self.status_lines = {}, {}
        self.brand = None
        if directory := os.environ.get("ACEKIT_BRANDING"):
            path = os.path.join(directory, f"{task.system}.png")
            if not os.path.exists(path):
                path = os.path.join(directory, "default.png")
            self.brand = Image.open(path).convert("RGB")
        self.heading = self._heading(by)

    def font(self, size, name="DejaVuSans"):
        if (size, name) not in self.fonts:
            path = os.path.join(os.environ["ACEKIT_FONTS"], f"{name}.ttf")
            self.fonts[size, name] = ImageFont.truetype(path, size * SCALE)
        return self.fonts[size, name]

    def _wrap(self, text, font, lines):
        """Split text into at most this many lines, or return None if it doesn't fit."""
        out = [""]
        for word in text.split():
            longer = f"{out[-1]} {word}".strip()
            if font.getlength(longer) <= PANEL * SCALE:
                out[-1] = longer
            elif out[-1] and font.getlength(word) <= PANEL * SCALE:
                out.append(word)
            else:
                return None
        return out if len(out) <= lines else None

    def _try_fit(self, text, sizes, lines, name="DejaVuSans", fewest=True):
        """The largest size that fits, on as few lines as possible unless `fewest` is off."""
        for count in range(1, lines + 1) if fewest else (lines,):
            for size in sizes:
                if wrapped := self._wrap(text, self.font(size, name), count):
                    return size, wrapped
        return None

    def _fit(self, text, *args):
        if fitted := self._try_fit(text, *args):
            return fitted
        raise SystemExit(f"too long for the video: {text!r}")

    def _heading(self, by):
        """The part that never changes, as (y, text, font, color)."""
        task, out, y = self.task, [], 24
        size, title = self._fit(task.title or task.id, range(30, 21, -1), 2, "DejaVuSans-Bold")
        rows = [(line, self.font(size, "DejaVuSans-Bold"), FG, size + 8) for line in title]
        about = " \u00b7 ".join(t for t in (PLATFORMS[task.system][1], task.region, task.revision) if t)
        size, about = self._fit(about, range(18, 11, -1), 1)
        rows += [(line, self.font(size), DIM, 28) for line in about]
        if by:
            size, lines = self._fit(f"Exploit by {by}", range(16, 13, -1), 2)
            rows += [(line, self.font(size), DIM, 20) for line in lines]
        for text, font, color, height in rows:
            out.append((y, text, font, color))
            y += height
        return out

    def _entering(self, index):
        entry = self.marks.get(PAYLOAD_ENTRY)
        return entry is not None and entry[0] <= index < sum(entry) + GRACE

    def draw(self, image, gb, index, before):
        """`before` is what the payload's memory held before the payload went in."""
        mask = self.inputs[index]
        if self.history and self.history[-1][0] == mask:
            self.history[-1][1] += 1
        else:
            self.history.append([mask, 1])
            del self.history[:-HISTORY]

        d = _Draw(image)
        d.rectangle((GAME_WIDTH, 0, WIDTH, HEIGHT), fill=BG)
        for y, text, font, color in self.heading:
            d.text((PAD, y), text, font=font, fill=color)

        done = self.executed_at
        done = done if done is not None and gb.nanoseconds >= done else None
        shown = gb.nanoseconds if done is None else done
        d.text((PAD, 164), _clock(shown),
               font=self.font(56 if shown < 3600 * 10**9 else 48, "DejaVuSansMono-Bold"),
               fill=GOOD if done else FG)

        self._status(d, gb, done, index)
        self._pad(d, mask)
        # The payload is only worth a look around the moment it takes over.
        if self.payload and before is not None and (
                self._entering(index) if done is None else gb.nanoseconds < done + LINGER):
            self._memory(d, gb, done, before)
        else:
            self._recent(d)
        d.rectangle((GAME_WIDTH, BRAND_TOP - 4, WIDTH, BRAND_TOP - 1), fill=IDLE)
        reach = GAME_WIDTH + (WIDTH - GAME_WIDTH) * (index + 1) // len(self.inputs)
        d.rectangle((GAME_WIDTH, BRAND_TOP - 4, reach, BRAND_TOP - 1), fill=GOOD if done else PRESSED)
        if self.brand:
            image.paste(self.brand, (GAME_WIDTH * SCALE, BRAND_TOP * SCALE))

    def _status(self, d, gb, done, index):
        text, color = "Playing the game", FG
        setup = self.marks.get(ACE_START, (len(self.inputs), 0))[0]
        if index >= setup:
            text = "Setting up the exploit"
        for first, count, message in self.subtitles:  # The latest one wins.
            # During the setup, a message stays until the next one. Falling back to
            # "Setting up the exploit" in every gap would flicker.
            if message not in (ACE_START, PAYLOAD_ENTRY) and first <= index and (
                    index < first + count or first >= setup):
                text = message
        if self._entering(index):
            text, color = "Entering the payload", PRESSED
        if done is not None:
            text, color = "Arbitrary code execution!", GOOD
            if self.payload.correct is False:
                text, color = "Payload ran, wrong result", BAD
        elif self.payload and index >= len(self.inputs) - SETTLE_FRAMES // 2:
            text, color = "Payload did not run", BAD
        size, lines = self._status_lines(text)
        for row, line in enumerate(lines):
            d.text((PAD, 232 + row * (size + 6)), line, font=self.font(size, "DejaVuSans-Bold"), fill=color)

    def _status_lines(self, text):
        if text not in self.status_lines:
            shown = text
            # Two large lines read better than one small one.
            while (fitted := self._try_fit(shown, (26, 25, 24), 1, "DejaVuSans-Bold")
                   or self._try_fit(shown, range(23, 15, -1), 2, "DejaVuSans-Bold", fewest=False)) is None:
                shown = shown.rstrip("\u2026")[:-1].rstrip() + "\u2026"
            self.status_lines[text] = fitted
        return self.status_lines[text]

    def _arrived(self, memory, before):
        """Which payload bytes have arrived, in whatever order they go in.

        A byte that was right all along only counts once everything before it is right.
        """
        code = self.payload.code
        prefix = len(os.path.commonprefix([memory, code]))
        return [now == want and (i < prefix or now != old)
                for i, (now, want, old) in enumerate(zip(memory, code, before))]

    def _pad(self, d, mask):
        top = 288
        for bit, (shape, x, y, w, h, label, _) in self.buttons:
            box = (PAD + x, top + y, PAD + x + w, top + y + h)
            fill = PRESSED if mask & bit else IDLE
            radius = {"rect": 5, "round": w // 2, "pill": h // 2}[shape]
            d.rounded_rectangle(box, radius, fill=fill)
            d.text((PAD + x + w // 2, top + y + h // 2), label, anchor="mm",
                   font=self.font(12 if shape == "pill" else 20, "DejaVuSansMono-Bold"),
                   fill=BG if mask & bit else DIM)

    def _memory(self, d, gb, done, before):
        code = self.payload.code
        # It was intact when it ran, but the memory is often reused right after.
        memory = gb.read(self.payload.addr, len(code)) if done is None else code
        arrived = self._arrived(memory, before)
        # Only 64 bytes fit, so show the part being filled in, and end on the first one.
        first = 0
        if done is None:
            parts = [arrived[i : i + 64] for i in range(0, len(code), 64)]
            open_ = [i for i, part in enumerate(parts) if not all(part)] or [len(parts) - 1]
            first = 64 * max(open_, key=lambda i: (sum(parts[i]), -i))
        d.text((PAD, LOWER), "Payload in memory" if done is None else "The payload that ran", font=self.font(16), fill=DIM)
        if done is None:
            d.text((PAD + PANEL, LOWER), f"{sum(arrived)} / {len(code)} bytes", anchor="ra",
                   font=self.font(16), fill=DIM)
        for i, byte in enumerate(memory[first : first + 64]):
            d.text((PAD + i % 16 * 26, LOWER + 26 + i // 16 * 22), f"{byte:02X}",
                   font=self.font(16, "DejaVuSansMono"), fill=GOOD if arrived[first + i] else IDLE)

    def _recent(self, d):
        d.text((PAD, LOWER), "Recent inputs", font=self.font(16), fill=DIM)
        for row, (mask, count) in enumerate(reversed(self.history)):
            y, color = LOWER + 26 + row * 22, FG if row == 0 else DIM
            if not mask:
                d.text((PAD, y), "nothing", font=self.font(16), fill=color)
            for i, (bit, (*_, symbol)) in enumerate(self.buttons):
                if mask & bit:
                    d.text((PAD + i * 26, y), symbol, font=self.font(16, "DejaVuSansMono"), fill=color)
            d.text((PAD + PANEL, y), f"{count} frame{'s' * (count != 1)}", anchor="ra",
                   font=self.font(16), fill=color)


class _Watch:
    """Follows one emulator: when the payload first ran, and which video frame is due."""

    def __init__(self, gb, payload, watch_from, entry):
        self.gb, self.payload, self.watch_from, self.entry = gb, payload, watch_from, entry
        self.before = None  # The payload's memory when the payload starts to go in.
        self.began = gb.nanoseconds
        self.executed_at = None

    def frame(self, index, mask):
        if self.payload and index == self.watch_from:
            self.gb.watch_payload(self.payload.addr, self.payload.code)
        if self.payload and index == self.entry:
            self.before = self.gb.read(self.payload.addr, len(self.payload.code))
        self.gb.frame(mask)
        if self.executed_at is None and self.payload and self.gb.payload_entered():
            self.executed_at = self.gb.nanoseconds

    def due(self):
        # Emulated frames can run long or short (for example while the screen is
        # off), so follow emulated time to stay in sync with the audio.
        return round((self.gb.nanoseconds - self.began) * self.gb.FPS / 1_000_000_000)


def _draw_segment(task, payload, inputs, subtitles, by, first, last, watch, path):
    """Draw input frames first..last-1. Returns the number of video frames."""
    gb = watch.gb
    encoder = subprocess.Popen([
        "ffmpeg", "-loglevel", "error", "-y",
        "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", f"{WIDTH * SCALE}x{HEIGHT * SCALE}",
        "-r", f"{gb.FPS.numerator}/{gb.FPS.denominator}", "-i", "-",
        # The HD color standard, and labels that say so. Players and YouTube assume it.
        "-vf", "scale=out_color_matrix=bt709:out_range=tv,format=yuv420p",
        "-colorspace", "bt709", "-color_primaries", "bt709", "-color_trc", "bt709", "-color_range", "tv",
        "-c:v", "libx264", "-preset", "veryfast", "-crf", "16",
        "-threads", "2", path,
    ], stdin=subprocess.PIPE)
    overlay = _Overlay(task, payload, inputs, subtitles, by, first, watch.executed_at)
    canvas = Image.new("RGB", (WIDTH * SCALE, HEIGHT * SCALE), BG)
    scale = min(GAME_WIDTH * SCALE // gb.WIDTH, HEIGHT * SCALE // gb.HEIGHT)
    size = (gb.WIDTH * scale, gb.HEIGHT * scale)
    corner = ((GAME_WIDTH * SCALE - size[0]) // 2, (HEIGHT * SCALE - size[1]) // 2)
    begin = written = watch.due()
    for index in range(first, last):
        watch.frame(index, inputs[index])
        overlay.executed_at = watch.executed_at
        game = Image.frombuffer("RGB", (gb.WIDTH, gb.HEIGHT), gb.pixels(), "raw", "BGRX", 0, 1)
        canvas.paste(game.resize(size, Image.NEAREST), corner)
        overlay.draw(canvas, gb, index, watch.before)
        if (due := watch.due()) > written:
            encoder.stdin.write(canvas.tobytes() * (due - written))
            written = due
    encoder.stdin.close()
    if encoder.wait():
        raise RuntimeError("ffmpeg failed")
    return written - begin


@dataclass(frozen=True)
class _Source:
    movie: bytes
    payload: Payload | None = None
    payload_input: int | None = None  # The first frame that depends on the payload.
    info: dict | None = None  # The submission's video.json.
    graded_on: str | None = None
    solved: bool = False  # The solve that made this movie passed grading.


def _load(source, payload_file, payload_addr):
    def read(path):
        with open(path, "rb") as f:
            return f.read()

    if os.path.isdir(source):  # Saved by `acekit grade --save`.
        report = json.loads(read(os.path.join(source, "report.json")))
        payload = Payload(read(os.path.join(source, "payload0.bin")),
                          int(report["payload_addr"], 16), report["trials"][0].get("result_correct"))
        return _Source(read(os.path.join(source, "movie0.bk2")), payload,
                       report["payload_input_frame"], report["video"], report["graded_on"], report["solved"])
    if payload_file is None:
        return _Source(read(source))
    if payload_addr is None:
        raise SystemExit("--payload also needs --payload-addr")
    return _Source(read(source), Payload(read(payload_file), payload_addr, None))


def _marks(subtitles):
    """When the movie says the ACE starts and the payload goes in: (first frame, frames)."""
    marks = {}
    for first, count, message in subtitles:  # The first of each kind counts.
        if message in (ACE_START, PAYLOAD_ENTRY):
            marks.setdefault(message, (first, count))
    return marks


def _attach(task, src, inputs, results):
    """Add what grading found out about the solve that made this movie."""
    graded = _load(results, None, None)
    other = read_movie(graded.movie, task.rom, task.console, task.max_frames, task.bios)
    shared = _shared_frames([inputs, other])
    # The same solve gives the same inputs until the payload goes in.
    marks = _marks(read_subtitles(src.movie))
    if PAYLOAD_ENTRY not in marks:
        raise SystemExit(f"--results needs a movie with a {PAYLOAD_ENTRY!r} subtitle")
    entry = marks[PAYLOAD_ENTRY][0]
    if shared < entry:
        raise SystemExit(f"not a movie by the solve in {results}: they differ from frame {shared}, "
                         f"but the payload goes in from frame {entry}")
    return replace(src, payload_input=min(shared, graded.payload_input), info=graded.info,
                   graded_on=graded.graded_on, solved=graded.solved)


def render(task, source, output, payload_file=None, payload_addr=None, start=0, segment=3000,
           results=None, by=None):
    src = _load(source, payload_file, payload_addr)
    inputs = read_movie(src.movie, task.rom, task.console, task.max_frames, task.bios)
    if results:
        src = _attach(task, src, inputs, results)
    inputs += [0] * SETTLE_FRAMES
    if not 0 <= start < len(inputs):
        raise SystemExit(f"--start must be below {len(inputs)}")
    if segment < 1:
        raise SystemExit("--segment must be at least 1")
    if src.payload and not src.payload.code:
        raise SystemExit("the payload is empty")
    subtitles = read_subtitles(src.movie)
    marks = _marks(subtitles)
    marks = {name: marks[message][0] for name, message in
             (("ace_start", ACE_START), ("payload_entry", PAYLOAD_ENTRY)) if message in marks}
    at = {}  # Mark name -> seconds into the video.
    workers = max(1, min(12, (os.cpu_count() or 1) - 2))

    with tempfile.TemporaryDirectory(prefix="ace-render-") as tmp, task.open() as gb:
        gb.play(inputs[:start])
        watch = _Watch(gb, src.payload, max(start, src.payload_input or 0),
                       max(start, marks.get("payload_entry", len(inputs))))
        segments, running, frames = [], [], 0
        with open(f"{tmp}/audio.pcm", "wb") as audio:
            for first in range(start, len(inputs), segment):
                last = min(first + segment, len(inputs))
                if len(running) == workers:
                    frames += running.pop(0)()
                segments.append(f"{tmp}/{len(segments)}.mp4")
                audio.flush()  # Or the copy would inherit unwritten sound.
                running.append(forked(_draw_segment, task, src.payload, inputs, subtitles, by, first, last,
                                      watch, segments[-1]))
                for index in range(first, last):
                    for name, frame in marks.items():
                        if index == frame:
                            at[name] = (gb.nanoseconds - watch.began) / 1e9
                    watch.frame(index, inputs[index])
                    audio.write(gb.audio())
        frames += sum(wait() for wait in running)
        total, seconds = gb.nanoseconds, (gb.nanoseconds - watch.began) / 1e9
        if not math.isclose(frames, seconds * gb.FPS, abs_tol=2) or frames < (len(inputs) - start) // 2:
            raise SystemExit(f"{frames} video frames for {seconds:.1f} seconds")
        with open(f"{tmp}/segments", "w") as f:
            f.writelines(f"file '{path}'\n" for path in segments)
        subprocess.run([
            "ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", f"{tmp}/segments",
            "-f", "s16le", "-ar", str(AUDIO_RATE), "-ac", "2", "-i", f"{tmp}/audio.pcm",
            "-c:v", "copy", "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", output,
        ], check=True)

    executed_at = watch.executed_at
    run = task.definition()
    with open(os.path.splitext(output)[0] + ".json", "w") as f:
        json.dump({
            "task": task.id, "system": task.system, "title": task.title or task.id,
            "emulator": f"{run['emulator']} ({run['core']})",
            **{k: run[k] for k in ("rom_name", "region", "revision", "rom_sha1", "bios_sha1")},
            "ace_seconds": None if executed_at is None else executed_at / 1e9,
            "result_correct": src.payload.correct if src.payload else None,
            "start_frame": start, "seconds": seconds, "marks": at, "info": src.info, "by": by,
            "graded_on": src.graded_on, "solved": src.solved,
            "video_bytes": os.path.getsize(output),
        }, f, indent=2)
    ran = "" if src.payload is None else (
        ", payload never ran" if executed_at is None else f", payload ran at {_clock(executed_at)}")
    print(f"{output}: {_clock(total)}{ran}")
