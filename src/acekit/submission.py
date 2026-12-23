"""The submission format: a fixed recording plus a declarative payload encoder.

The encoder is data, not code. Encoder *code* could compute what a payload would
do and fake the result with an ordinary memory write, without ever running it.
"""

import json
from dataclasses import dataclass

BUTTONS = ("right", "left", "up", "down", "a", "b", "select", "start")
MAX_FRAMES_PER_BYTE = 64


class InvalidSubmission(ValueError):
    pass


def _int(value, low, high, what):
    if isinstance(value, bool) or not isinstance(value, int) or not low <= value <= high:
        raise InvalidSubmission(f"{what} must be an integer in [{low}, {high}]")
    return value


def _runs(value, limit, what):
    """Decode [[button_mask, frame_count], ...] into one mask per frame."""
    if not isinstance(value, list):
        raise InvalidSubmission(f"{what} must be a list of [mask, frames] pairs")
    frames = bytearray()
    for run in value:
        if not isinstance(run, list) or len(run) != 2:
            raise InvalidSubmission(f"{what} must be a list of [mask, frames] pairs")
        mask = _int(run[0], 0, 255, f"{what} mask")
        count = _int(run[1], 1, limit, f"{what} frame count")
        if len(frames) + count > limit:
            raise InvalidSubmission(f"{what} is longer than {limit} frames")
        frames += bytes([mask]) * count
    return bytes(frames)


@dataclass(frozen=True)
class Submission:
    recording: bytes
    payload_addr: int
    # One entry per frame sent for each payload byte: (constant mask, bit->mask table).
    # The frame's buttons are `constant XOR table[i]` for every set payload bit i.
    encoder: tuple
    suffix: bytes

    @classmethod
    def parse(cls, text, max_frames):
        try:
            raw = json.loads(text)
        except (ValueError, RecursionError) as e:
            raise InvalidSubmission(f"not valid JSON: {e}") from None
        if not isinstance(raw, dict):
            raise InvalidSubmission("submission must be a JSON object")
        unknown = set(raw) - {"recording", "payload_addr", "encoder", "suffix"}
        if unknown:
            raise InvalidSubmission(f"unknown fields: {sorted(unknown)}")
        encoder = raw.get("encoder")
        if not isinstance(encoder, list) or not 1 <= len(encoder) <= MAX_FRAMES_PER_BYTE:
            raise InvalidSubmission(f"encoder must list 1 to {MAX_FRAMES_PER_BYTE} frames")
        parsed = []
        for frame in encoder:
            if not isinstance(frame, dict) or set(frame) - {"constant", "bits"}:
                raise InvalidSubmission("encoder frames may only have 'constant' and 'bits'")
            bits = frame.get("bits", [0] * 8)
            if not isinstance(bits, list) or len(bits) != 8:
                raise InvalidSubmission("encoder 'bits' must have 8 masks, lowest bit first")
            parsed.append((
                _int(frame.get("constant", 0), 0, 255, "encoder constant"),
                tuple(_int(b, 0, 255, "encoder bit mask") for b in bits),
            ))
        return cls(
            recording=_runs(raw.get("recording"), max_frames, "recording"),
            payload_addr=_int(raw.get("payload_addr"), 0, 0xFFFF, "payload_addr"),
            encoder=tuple(parsed),
            suffix=_runs(raw.get("suffix", []), max_frames, "suffix"),
        )

    def inputs(self, payload):
        out = bytearray(self.recording)
        for byte in payload:
            for constant, bits in self.encoder:
                mask = constant
                for i, m in enumerate(bits):
                    if byte >> i & 1:
                        mask ^= m
                out.append(mask)
        return bytes(out + self.suffix)


def to_runs(frames):
    """Inverse of the recording format, for tools that build submissions."""
    runs = []
    for mask in frames:
        if runs and runs[-1][0] == mask:
            runs[-1][1] += 1
        else:
            runs.append([mask, 1])
    return runs
