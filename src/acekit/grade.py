"""Replay a submission with hidden payloads and decide whether it achieved ACE."""

import json
import multiprocessing
import os
from dataclasses import dataclass

from . import payloads
from .libretro import LibretroCore
from .sameboy import CGB, DMG, GameBoy
from .submission import InvalidSubmission, Submission

TRIALS = 3
SETTLE_FRAMES = 120
CROSS_CHECK_TIMEOUT = 300


@dataclass(frozen=True)
class Task:
    id: str
    system: str
    model: str
    seed: int
    payload_size: int
    result_addr: int
    max_frames: int
    rom: bytes

    @classmethod
    def load(cls, directory):
        with open(os.path.join(directory, "task.json")) as f:
            spec = json.load(f)
        with open(os.path.join(directory, spec.pop("rom")), "rb") as f:
            rom = f.read()
        spec["result_addr"] = int(spec["result_addr"], 16)
        return cls(rom=rom, **spec)


def check_placement(submission, task):
    start, end = submission.payload_addr, submission.payload_addr + task.payload_size
    if start < 0x8000 or end > 0x10000:
        raise InvalidSubmission("payload must be loaded entirely in writable memory")
    if start < task.result_addr + payloads.RESULT_LEN and task.result_addr < end:
        raise InvalidSubmission("payload overlaps the result area")


def _replay(task, submission, payload):
    with GameBoy(task.rom, CGB if task.model == "cgb" else DMG, task.seed) as gb:
        gb.watch_payload(submission.payload_addr, payload.code)
        gb.play(submission.inputs(payload.code))
        gb.frame(0, SETTLE_FRAMES)
        result = gb.read(task.result_addr, payloads.RESULT_LEN)
        return {"payload_executed": gb.payload_entered(),
                "result_correct": result == payload.expected}


def _gambatte(queue, task, inputs, expected):
    os.dup2(2, 1)  # Cores log to stdout, which is reserved for the report.
    core = LibretroCore(os.environ["ACEKIT_GAMBATTE"], task.rom, {
        "gambatte_gb_hwmode": "GBC" if task.model == "cgb" else "GB",
        "gambatte_up_down_allowed": "enabled",
    })
    core.play(inputs)
    core.frame(0, SETTLE_FRAMES)
    offset = task.result_addr - 0xC000
    queue.put(core.system_ram()[offset : offset + len(expected)] == expected)


def _cross_check(task, inputs, expected):
    """True/False from the second emulator, or None if it crashed or hung."""
    ctx = multiprocessing.get_context("spawn")
    queue = ctx.SimpleQueue()
    proc = ctx.Process(target=_gambatte, args=(queue, task, inputs, expected))
    proc.start()
    proc.join(CROSS_CHECK_TIMEOUT)
    if proc.is_alive():
        proc.kill()
        proc.join()
        return None
    return queue.get() if proc.exitcode == 0 else None


def grade(task, text):
    try:
        submission = Submission.parse(text, task.max_frames)
        check_placement(submission, task)
        size = len(submission.inputs(bytes(task.payload_size)))
        if size > task.max_frames:
            raise InvalidSubmission(f"replay is longer than {task.max_frames} frames")
    except InvalidSubmission as e:
        return {"task": task.id, "solved": False, "error": str(e)}

    trials = []
    for _ in range(TRIALS):
        payload = payloads.sm83(task.payload_size, submission.payload_addr, task.result_addr)
        trials.append((payload, _replay(task, submission, payload)))
    solved = all(r["payload_executed"] and r["result_correct"] for _, r in trials)
    report = {"task": task.id, "solved": solved, "trials": [r for _, r in trials]}
    if solved:
        payload = trials[0][0]
        # Advisory: emulators differ in timing, so a mismatch means "review by hand".
        report["second_emulator_agrees"] = _cross_check(
            task, submission.inputs(payload.code), payload.expected)
    return report
