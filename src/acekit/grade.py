"""Helpers for replays. The grader itself is in kit/src/grade.rs."""

import multiprocessing

from ._native import SETTLE_FRAMES  # noqa: F401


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
