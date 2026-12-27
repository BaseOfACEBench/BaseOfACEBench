"""A stalled command is stopped, and a slow one is not. Limits are lowered to keep this short."""

import os
import subprocess
import sys
import time

RUN = """
import sys; sys.path.insert(0, sys.argv.pop(1))
import run_unless_stalled as r
r.MAX_BUSY, r.MAX_IDLE = 4, 4
r.main()
"""


def run(script):
    r = subprocess.run([sys.executable, "-c", RUN, sys.argv[1], "progress", sys.executable, "-c", script],
                       stderr=subprocess.PIPE, text=True)
    return r.returncode, r.stderr


BUSY = "import time\nwhile time.process_time() < {}: pass\n"
STEP = "open('progress', 'a').write('x')\n"
assert run("raise SystemExit(3)")[0] == 3
assert "stalled" in run("import time; time.sleep(600)")[1]
assert "stalled" in run("while True: pass")[1]
# Frozen, but not quite asleep.
assert "stalled" in run("import time\nwhile True:\n time.sleep(0.05)\n for _ in range(20000): pass")[1]
# If it is stopped itself, it must not leave the command behind.
stopped = subprocess.Popen([sys.executable, "-c", RUN, sys.argv[1], "progress", "sh", "-c", "echo $$ > pid; exec sleep 600"],
                           stderr=subprocess.DEVNULL)
while not (os.path.exists("pid") and open("pid").read().strip()):
    time.sleep(0.1)
stopped.terminate()
stopped.wait(30)
with open("pid") as f:
    stat = f"/proc/{f.read().strip()}/stat"


def runs():
    try:
        with open(stat) as f:
            return f.read().rpartition(")")[2].split()[0] not in "ZX"
    except OSError:
        return False


deadline = time.monotonic() + 30
while runs():
    assert time.monotonic() < deadline, "the command still runs"
    time.sleep(0.1)
# More work than the limit in total, but with progress in between.
assert run("".join(BUSY.format(2 * i) + STEP for i in range(1, 5))) == (0, "")
