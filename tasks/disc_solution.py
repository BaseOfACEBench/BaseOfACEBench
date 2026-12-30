"""disc_solution.py <solve> <old console> <new console>: make a solution for a cartridge work for the same game on a disc."""
import pathlib
import re
import sys

path, old, new = pathlib.Path(sys.argv[1]), *sys.argv[2:]
text = path.read_text()
for pattern, replacement in (
    (r"^from acekit\.bk2 .*\n", r"\g<0>from acekit.task import Task\n"),
    (r'^with open\((ROM|"/task/[^"]*"), "rb"\) as f:\n    rom = f\.read\(\)\n', 'task = Task.load("/task/")\nrom = task.rom\n'),
    (r'\brom, (CONSOLE|"[A-Z0-9_]+"), ', r"\g<0>task.bios, "),
):
    text, count = re.subn(pattern, replacement, text, flags=re.M)
    assert count == 1, pattern
assert f'"{old}"' in text
path.write_text(text.replace(f'"{old}"', f'"{new}"'))
path.chmod(0o755)
