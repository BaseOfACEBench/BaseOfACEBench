"""Decide whether a submission achieves ACE, using hidden payloads."""

import json
import multiprocessing
import os
import subprocess
import tempfile
from dataclasses import dataclass

from . import payloads
from .bk2 import CONSOLES, CORE, POWER, InvalidMovie, read_movie
from .libretro import LibretroCore
from .sameboy import GameBoy
from .submission import InvalidSubmission, Submission

TRIALS = 3
SETTLE_FRAMES = 120
CROSS_CHECK_TIMEOUT = 300


@dataclass(frozen=True)
class Task:
    id: str
    system: str
    core: str
    console: str
    payload_size: int
    result_addr: int
    max_frames: int
    rom: bytes
    directory: str

    @classmethod
    def load(cls, directory):
        with open(os.path.join(directory, "task.json")) as f:
            spec = json.load(f)
        with open(os.path.join(directory, spec.pop("rom")), "rb") as f:
            rom = f.read()
        spec["result_addr"] = int(spec["result_addr"], 16)
        task = cls(rom=rom, directory=directory, **spec)
        if task.core != CORE or task.console not in CONSOLES:
            raise ValueError(f"unsupported machine: {task.core} {task.console}")
        return task


def check_placement(addr, task):
    end = addr + task.payload_size
    if addr < 0x8000 or end > 0x10000:
        raise InvalidSubmission("payload must be loaded entirely in writable memory")
    if addr < task.result_addr + payloads.RESULT_LEN and task.result_addr < end:
        raise InvalidSubmission("payload overlaps the result area")


def _replay(task, addr, payload, inputs):
    with GameBoy(task.rom, task.console) as gb:
        gb.watch_payload(addr, payload.code)
        gb.play(inputs)
        gb.frame(0, SETTLE_FRAMES)
        result = gb.read(task.result_addr, payloads.RESULT_LEN)
        return {"payload_executed": gb.payload_entered(),
                "result_correct": result == payload.expected}


def _bizhawk(task, movie, expected):
    """Play the movie in the real BizHawk application."""
    with tempfile.TemporaryDirectory() as tmp:
        for name, data in (("game.gb", task.rom), ("movie.bk2", movie)):
            with open(os.path.join(tmp, name), "wb") as f:
                f.write(data)
        proc = subprocess.run(
            [os.environ["ACE_BIZHAWK"], f"{tmp}/game.gb", f"{tmp}/movie.bk2",
             str(task.result_addr), str(len(expected)), str(SETTLE_FRAMES)],
            stdout=subprocess.PIPE, text=True)
        if proc.returncode:
            raise RuntimeError("BizHawk did not run; this is not a verdict")
        return proc.stdout.strip() == expected.hex()


def _gambatte(queue, task, inputs, expected):
    os.dup2(2, 1)  # Cores log to stdout, which is reserved for the report.
    core = LibretroCore(os.environ["ACEKIT_GAMBATTE"], task.rom, {
        "gambatte_gb_hwmode": "GB" if task.console == "DMG_B" else "GBC",
        "gambatte_up_down_allowed": "enabled",
    })
    core.play(inputs)
    core.frame(0, SETTLE_FRAMES)
    offset = task.result_addr - 0xC000
    queue.put(core.system_ram()[offset : offset + len(expected)] == expected)


def _second_emulator(task, inputs, expected):
    """True/False from Gambatte, or None if it can't play this movie."""
    if any(mask & POWER for mask in inputs):
        return None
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


def grade(task, path, save_dir=None):
    """Returns the report. `save_dir` keeps the payloads and movies for rendering."""
    try:
        submission = Submission(path)
        check_placement(submission.payload_addr, task)
        # Generated only now that the submission is loaded and can no longer change.
        secret = [payloads.sm83(task.payload_size, submission.payload_addr, task.result_addr)
                  for _ in range(TRIALS)]
        movies = submission.solve([p.code for p in secret], task.directory)
    except InvalidSubmission as e:
        return {"task": task.id, "solved": False, "error": str(e)}

    trials, inputs = [], [None] * TRIALS
    for i, (payload, movie) in enumerate(zip(secret, movies)):
        if movie is None:
            trials.append({"error": "solve did not produce a movie"})
            continue
        try:
            inputs[i] = read_movie(movie, task.rom, task.console, task.max_frames)
        except InvalidMovie as e:
            trials.append({"error": str(e)})
            continue
        trials.append(_replay(task, submission.payload_addr, payload, inputs[i]))
    solved = all(t.get("payload_executed") and t.get("result_correct") for t in trials)
    report = {"task": task.id, "solved": solved, "trials": trials,
              "payload_addr": f"0x{submission.payload_addr:04X}"}
    if solved:
        if "ACE_BIZHAWK" in os.environ:
            report["bizhawk_agrees"] = _bizhawk(task, movies[0], secret[0].expected)
            report["solved"] = report["bizhawk_agrees"]
        # Advisory: emulators differ in timing, so a mismatch means "review by hand".
        report["second_emulator_agrees"] = _second_emulator(task, inputs[0], secret[0].expected)
    if save_dir:
        os.makedirs(save_dir)
        for i, (payload, movie) in enumerate(zip(secret, movies)):
            with open(os.path.join(save_dir, f"payload{i}.bin"), "wb") as f:
                f.write(payload.code)
            if movie is not None:
                with open(os.path.join(save_dir, f"movie{i}.bk2"), "wb") as f:
                    f.write(movie)
        with open(os.path.join(save_dir, "report.json"), "w") as f:
            json.dump(report, f, indent=2)
    return report
