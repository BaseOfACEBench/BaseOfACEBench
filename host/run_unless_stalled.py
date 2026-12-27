"""Run a command, and kill it if it stalls: run_unless_stalled.py PROGRESS_FILE COMMAND...

A time limit would also kill a healthy command on a busy computer. So this counts what the
command got to do since PROGRESS_FILE last changed. It has stalled if it used a lot of CPU
time since then, or was idle for long: hardly running, nor waiting for a CPU or disk. A frozen
BizHawk still wakes up now and then, and on a busy computer it waits for a CPU each time.
"""

import glob
import os
import signal
import subprocess
import sys
import time

MAX_BUSY = 180  # CPU seconds without progress. Starting BizHawk takes about 10.
MAX_IDLE = 20


def activity(session, seen):
    """Seconds that the session's threads ran and waited since the last call, and if any waits for a disk."""
    ran = waited = 0
    disk = False
    for path in glob.glob("/proc/[0-9]*/task/*"):
        try:
            with open(f"{path}/stat") as f:
                fields = f.read().rpartition(")")[2].split()
            if int(fields[3]) != session:
                continue
            with open(f"{path}/schedstat") as f:
                now = [int(v) / 1e9 for v in f.read().split()[:2]]
        except (OSError, ValueError, IndexError):
            continue  # The thread has just ended.
        before = seen.get(path, (0, 0))
        seen[path] = now
        ran += max(0, now[0] - before[0])
        waited += max(0, now[1] - before[1])
        disk |= fields[0] == "D"
    return ran, waited, disk


def main():
    progress, command = sys.argv[1], sys.argv[2:]
    stopped = []  # Only noted, so that `finally` always runs.
    signal.signal(signal.SIGTERM, lambda *_: stopped.append(True))
    process = subprocess.Popen(command, start_new_session=True)
    seen, last, busy, idle, then = {}, None, 0, 0, time.monotonic()
    try:
        while process.poll() is None:
            time.sleep(1)
            if stopped:
                sys.exit("stopped")
            now = time.monotonic()
            ran, waited, disk = activity(process.pid, seen)
            changed = os.stat(progress).st_size if os.path.exists(progress) else None
            if changed != last:
                last, busy, idle = changed, 0, 0
            elif disk or ran + waited > 0.3 * (now - then):
                busy += ran
            else:
                # At most one second per look, in case this process itself had to wait.
                idle += min(1, now - then)
            then = now
            if busy > MAX_BUSY or idle > MAX_IDLE:
                sys.exit(f"stalled: no progress in {busy:.0f} s of CPU time and {idle:.0f} idle s")
    finally:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    sys.exit(process.returncode)


if __name__ == "__main__":
    main()
