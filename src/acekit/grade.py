"""Decide whether a submission achieves ACE, using hidden payloads."""

import datetime
import json
import multiprocessing
import os
import resource

from . import payloads
from .bk2 import CONSOLES, InvalidMovie, read_movie
from .libretro import LibretroCore
from .submission import InvalidSubmission, Submission
from .systems import SYSTEMS
from .task import sha1

SETTLE_FRAMES = 120
CROSS_CHECK_CPU_SECONDS = 600  # Not real time, so that a busy computer gives the same report.


def check_placement(addr, size, task):
    system, end = SYSTEMS[task.system], addr + size
    if not any(start <= addr and end <= stop for start, stop in system.ram):
        raise InvalidSubmission("payload must be loaded entirely in writable memory")
    if addr % system.align:
        raise InvalidSubmission(f"payload_addr must be a multiple of {system.align}")
    if addr < task.result_addr + payloads.RESULT_LEN and task.result_addr < end:
        raise InvalidSubmission("payload overlaps the result area")


def forked(fn, *args):
    """Start fn(*args) in a copy of this process, emulator state included.

    Returns a function that waits for the result. It raises ChildProcessError if
    the copy died, for example because a movie crashed the emulator.
    """
    ctx = multiprocessing.get_context("fork")
    receiver, sender = ctx.Pipe(duplex=False)

    def child():
        receiver.close()
        sender.send(fn(*args))

    proc = ctx.Process(target=child)
    proc.start()
    sender.close()

    def result():
        try:
            return receiver.recv()
        except EOFError:
            raise ChildProcessError("the emulator process died") from None
        finally:
            proc.join()
    return result


def _shared_frames(movies):
    """How many frames at the start are the same in every movie."""
    if len(movies) < 2:
        return 0
    count = 0
    for masks in zip(*movies):
        if any(m != masks[0] for m in masks):
            break
        count += 1
    return count


def _finish(task, gb, addr, payload, inputs):
    gb.watch_payload(addr, payload.code)
    entered_at = None
    for mask in (*inputs, *[0] * SETTLE_FRAMES):
        gb.frame(mask)
        if entered_at is None and gb.payload_entered():
            entered_at = gb.nanoseconds / 1e9
    result = gb.read(task.result_addr, payloads.RESULT_LEN)
    return {"payload_executed": gb.payload_entered(),
            "payload_seconds": entered_at,
            "result_correct": result == payload.expected}


def _replay_all(task, addr, secret, inputs):
    """Replay every valid movie. Returns {index: outcome}.

    Until the movies differ, the console can't know which payload it will get, so
    no payload can have run. That part is replayed once, without following every
    instruction, which matters for movies hours long.
    """
    valid = [i for i, masks in enumerate(inputs) if masks is not None]
    if not valid:
        return {}

    def run():
        shared = _shared_frames([inputs[i] for i in valid])
        with task.open() as gb:
            gb.play(inputs[valid[0]][:shared])
            waits = {i: forked(_finish, task, gb, addr, secret[i], inputs[i][shared:])
                     for i in valid}
            return {i: _outcome(wait) for i, wait in waits.items()}

    outcome = _outcome(forked(run))
    return dict.fromkeys(valid, outcome) if "error" in outcome else outcome


def _outcome(wait):
    try:
        return wait()
    except ChildProcessError as e:
        return {"error": str(e)}


def _gambatte(queue, task, inputs, expected):
    resource.setrlimit(resource.RLIMIT_CPU, (CROSS_CHECK_CPU_SECONDS,) * 2)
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
    if task.system != "gameboy" or any(mask & CONSOLES[task.console].mask("power") for mask in inputs):
        return None
    ctx = multiprocessing.get_context("spawn")
    queue = ctx.SimpleQueue()
    proc = ctx.Process(target=_gambatte, args=(queue, task, inputs, expected))
    proc.start()
    proc.join()
    return queue.get() if proc.exitcode == 0 else None


def grade(task, path, save_dir=None):
    """Returns the report. `save_dir` keeps the payloads and movies for rendering."""
    try:
        submission = Submission(path)
        check_placement(submission.payload_addr, task.payload_size, task)
        # Generated only now that the submission is loaded and can no longer change.
        make = SYSTEMS[task.system].payload
        secret = payloads.trials(make, task.payload_size, submission.payload_addr, task.result_addr)
        required = len(secret)
        claim = _claimed(submission, task)
        if claim and "error" not in claim:
            secret.append(make(claim["size"], submission.payload_addr, task.result_addr))
        movies = submission.solve([p.code for p in secret], task)
    except InvalidSubmission as e:
        return {"run": task.definition(), "solved": False, "error": str(e)}

    trials, inputs = [{} for _ in secret], [None] * len(secret)
    for i, movie in enumerate(movies):
        if movie is None:
            trials[i] = {"error": "solve did not produce a movie"}
            continue
        try:
            inputs[i] = read_movie(movie, task.rom, task.console, task.max_frames, task.bios)
        except InvalidMovie as e:
            trials[i] = {"error": str(e)}
    for i, outcome in _replay_all(task, submission.payload_addr, secret, inputs).items():
        trials[i] = {"payload_sha1": sha1(secret[i].code), "movie_sha1": sha1(movies[i]),
                     "frames": len(inputs[i]), **outcome}
    if len(trials) > required:  # Reported, but not part of the verdict.
        claim |= trials.pop()
    solved = all(t.get("payload_executed") and t.get("result_correct") for t in trials)
    report = {"run": task.definition(), "payload_addr": f"0x{submission.payload_addr:0{4 if submission.payload_addr < 1 << 16 else 8}X}",
              "graded_on": datetime.datetime.now(datetime.timezone.utc).date().isoformat(),
              "solved": solved, "trials": trials,
              # When the payload started, in emulated time since power-on. The slowest one counts.
              "payload_seconds": max(t["payload_seconds"] for t in trials) if solved else None,
              # Inputs depend on the payload from here on.
              "payload_input_frame": _shared_frames([m for m in inputs[:required] if m is not None]),
              "max_payload": claim,
              "video": submission.video}
    if submission.video_error:
        report["video_error"] = submission.video_error
    if save_dir:
        os.makedirs(save_dir)
        for i, (payload, movie) in enumerate(zip(secret, movies)):
            name = i if i < required else "_max"
            _write(save_dir, f"payload{name}.bin", payload.code)
            if movie is not None:
                _write(save_dir, f"movie{name}.bk2", movie)
    if solved:
        # Advisory: emulators differ in timing, so a mismatch means "review by hand".
        report["second_emulator_agrees"] = _second_emulator(task, inputs[0], secret[0].expected)
    if save_dir:
        _write(save_dir, "report.json", json.dumps(report, indent=2).encode())
    return report


def _claimed(submission, task):
    """The bigger payload size that a solve says it takes, or None."""
    if submission.max_payload_error:
        return {"error": submission.max_payload_error}
    size = submission.max_payload_size
    if size is None or size <= task.payload_size:
        return None
    try:
        check_placement(submission.payload_addr, size, task)
    except InvalidSubmission as e:
        return {"size": size, "error": str(e)}
    return {"size": size}


def _write(directory, name, data):
    with open(os.path.join(directory, name), "wb") as f:
        f.write(data)
