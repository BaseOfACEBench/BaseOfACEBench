"""A local run names each file of its task, and refuses one that is wrong or missing. Takes task directories."""

import shutil
import sys
import types
from pathlib import Path

from local_vm import describe, task_files

args = types.SimpleNamespace(memory=1, cores=1, disk="1G", no_network=True, command=[])
for n, original in enumerate(sys.argv[1:]):
    run = describe(Path(original), args, {"ACE_IMAGE": "x"})
    names = [file["file"] for file in task_files(run["task"])]
    assert {*names, "task.json"} == set(run["files_sha1"])
    for name in names:
        for change in (lambda path: path.unlink(), lambda path: path.write_bytes(b"wrong")):
            task = Path(f"broken{n}")
            shutil.copytree(original, task)
            for path in (task, task / name):
                path.chmod(0o755)
            change(task / name)
            try:
                describe(task, args, {"ACE_IMAGE": "x"})
                raise AssertionError(f"accepted a wrong {name}")
            except SystemExit as e:
                assert name in str(e)
            shutil.rmtree(task)
print("local runs check every file")
