"""A stalled command is stopped, and a slow one is not. Limits are lowered to keep this short."""

import subprocess
import sys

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
# More work than the limit in total, but with progress in between.
assert run("".join(BUSY.format(2 * i) + STEP for i in range(1, 5))) == (0, "")
