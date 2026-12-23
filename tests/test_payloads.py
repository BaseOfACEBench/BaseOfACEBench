import json
import os
import shutil
import sys
import tempfile

from acekit.payloads import MAX_TRIALS, MIN_TRIALS, trials
from acekit.systems import SYSTEMS
from acekit.task import InvalidTask, Task

for name, system in SYSTEMS.items():
    addr = system.ram[-1][0]
    for _ in range(200):
        made = trials(system.payload, system.payload_size, addr, addr + 0x800)
        assert {len(p.code) for p in made} == {system.payload_size}
        assert MIN_TRIALS <= len(made) <= MAX_TRIALS
        assert set(b"".join(p.code for p in made)) == set(range(256)), f"{name} misses byte values"
        assert all(any(a == b for a, b in zip(p.code, p.code[1:])) for p in made)
        assert len({p.expected for p in made}) == len(made)
    print(name, len(made), "payloads")


def load(**changes):
    with tempfile.TemporaryDirectory() as tmp:
        shutil.copytree(sys.argv[1], f"{tmp}/task", copy_function=shutil.copyfile)
        os.chmod(f"{tmp}/task", 0o755)
        with open(f"{tmp}/task/task.json") as f:
            spec = json.load(f)
        with open(f"{tmp}/task/task.json", "w") as f:
            json.dump(spec | changes, f)
        return Task.load(f"{tmp}/task").payload_size


assert load() == 64
assert load(payload_size=48, payload_size_reason="little free memory") == 48
for bad in ({"payload_size": 65}, {"payload_size": 48}, {"payload_size": 20, "payload_size_reason": "x"}):
    try:
        load(**bad)
    except InvalidTask as e:
        print("refused:", e)
    else:
        raise AssertionError(f"accepted {bad}")
