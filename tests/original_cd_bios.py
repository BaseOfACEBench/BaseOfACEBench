"""Test original BIOS files of the Saturn and Sega CD, which can't be in this repo: does each start a game of ours, and does
a solve then work here and in BizHawk?

original_cd_bios.py <Sega CD program.bin> <its solution> <Saturn program.bin> <its solution> <tasks folder> <expected_result.py> <BIOS>...

A real BIOS only starts a disc that has Sega's own code. The BIOS files have the same code, so this takes it from there.
"""

import hashlib
import json
import pathlib
import subprocess
import sys
import tempfile
import time
from concurrent.futures import ThreadPoolExecutor

from acekit import _native
from acekit.psx import discs

SEGACD, SEGACD_SOLUTION, SATURN, SATURN_SOLUTION, TASKS, EXPECTED = map(pathlib.Path, sys.argv[1:7])
SATURN_CODE = "96b8ea48819cfa589f24c40aa149c224c420dccf38b730f00156efe25c9bbc8f"
START = {"segacd": 0x80, "saturn": 0x08}
LIMIT = 60 * 60  # Frames until the game must have started


def identify(path):
    """The system, the possible consoles with the disc's region, and Sega's code."""
    bios = path.read_bytes()
    if len(bios) == 0x20000 and bios[0x120:0x127] in (b"SEGA-CD", b"MEGA-CD"):
        region = chr(bios[0x1F0])
        at, size = bios.find(bytes.fromhex("43fa000a4eb80364")), {"U": 0x584, "E": 0x56E}.get(region)
        code = bios[at:at + size] if at >= 0 and size else None
        return "segacd", {"U": ["SCD_US"], "E": ["SCD_EU"], "J": ["SCD_JP"]}[region], code
    if len(bios) == 0x80000:
        code = bios[0x6200:0x6F00]
        if hashlib.sha256(code).hexdigest() == SATURN_CODE:
            return "saturn", ["SAT_US", "SAT_EU", "SAT_JP"], code
    sys.exit(f"{path}: not a BIOS of a Saturn or Sega CD that this knows")


def make(folder, system, console, code):
    folder.mkdir()
    (folder / "code.bin").write_bytes(code)
    builder = TASKS / ("genesis" if system == "segacd" else "saturn") / "cd/build_disc.py"
    program = [SEGACD, "0xFFA000"] if system == "segacd" else [SATURN]
    region = {"US": "U", "EU": "E", "JP": "J"}[console[4:]]
    subprocess.run([sys.executable, builder, *program, folder, region, folder / "code.bin"], check=True)


def boot(console, folder, bios, system):
    """The input that gets from power-on to the game: Start, now and then. None if the BIOS is for another region."""
    program = (SEGACD if system == "segacd" else SATURN).read_bytes()[:64]
    where = 0xFFA000 if system == "segacd" else 0x06002E20
    try:
        machine = _native.Console(console, discs(folder / "game.cue"), bios, False)
    except ValueError:
        return None
    inputs = []
    while len(inputs) < LIMIT:
        step = [START[system] if len(inputs) % 240 == 180 and len(inputs) > 600 else 0] * 4 + [0] * 56
        machine.play(step)
        inputs += step
        pc = machine.registers()[16]
        if machine.read(where, 64) == program and where <= pc < where + 0x1000:
            return inputs + [0] * 60
    return []


def test(folder, path, system, console, code, delay):
    name, bios = f"{path.name} as {console}", path.read_bytes()
    make(folder, system, console, code)
    inputs = boot(console, folder, bios, system)
    if inputs is None:
        return None
    if not inputs:
        return f"{name}: the game did not start", False

    task, solution, results = (folder / part for part in ("task", "solution", "results"))
    for made in (task, solution):
        made.mkdir()
    files = [folder / f"game{part}" for part in (".cue", " (Track 1).bin", " (Track 2).bin")]
    for file in files:
        file.rename(task / file.name)
    (task / "bios.bin").write_bytes(bios)
    cue, *tracks = ({"file": f.name, "sha1": hashlib.sha1((task / f.name).read_bytes()).hexdigest()} for f in files)
    spec = {
        "id": "test/original-bios", "system": "genesis" if system == "segacd" else "saturn", "console": console,
        "core": "Genplus-gx" if system == "segacd" else "Saturnus", "rom": {**cue, "files": tracks},
        "bios": {"file": "bios.bin", "sha1": hashlib.sha1(bios).hexdigest()},
        "result_addr": "0xFF9000" if system == "segacd" else "0x06021000", "max_frames": 36000,
    }
    (task / "task.json").write_text(json.dumps(spec))
    source = SEGACD_SOLUTION if system == "segacd" else SATURN_SOLUTION
    solve = (source / "solve").read_text().replace("/task/", f"{task}/").replace("SCD_US", console)
    wait = "bytes(400) + " if system == "segacd" else "[0] * 400 + "
    assert solve.count(wait) == 1 and solve.startswith("#!/usr/bin/env python3")
    solve = solve.replace(wait, f"bytes({inputs}) + " if system == "segacd" else f"{inputs} + ")
    solve = solve.replace("#!/usr/bin/env python3", f"#!{sys.executable}")
    (solution / "manifest.json").write_bytes((source / "manifest.json").read_bytes())
    (solution / "solve").write_text(solve)
    (solution / "solve").chmod(0o755)
    graded = subprocess.run(["acekit", "grade", task, solution, "--save", results], capture_output=True, text=True)
    if graded.returncode:
        return f"{name}: FAILED in our grader\n{graded.stdout}{graded.stderr}", False
    time.sleep(delay)  # Two copies that start at once can pick the same hidden screen.
    kind = f"GEN+CD_BIOS_{console[4:]}" if system == "segacd" else f"SAT+{'J' if console == 'SAT_JP' else 'U'}"
    played = subprocess.run(["ace-bizhawk-check", task / "game.cue", results / "movie0.bk2", spec["result_addr"], "16", "120", kind,
                             task / "bios.bin"], capture_output=True, text=True)
    want = subprocess.run([sys.executable, EXPECTED, spec["system"], results / "payload0.bin"], capture_output=True, text=True, check=True)
    good = played.stdout.strip() == want.stdout.strip()
    return f"{name}: solved in our grader, {'the same' if good else 'NOT the same'} in BizHawk" + ("" if good else played.stderr), good


cases = []
for path in map(pathlib.Path, sys.argv[7:]):
    system, consoles, code = identify(path)
    if code is None:
        print(f"{path.name}: does not have the code that discs need, so this can't test it")
        continue
    cases += [(path, system, console, code) for console in consoles]
if not cases:
    sys.exit("nothing to test")
with tempfile.TemporaryDirectory() as folder, ThreadPoolExecutor(4) as pool:
    outcomes = list(pool.map(lambda c: test(pathlib.Path(folder) / str(c[0]), *c[1], c[0] % 4 * 5), enumerate(cases)))
outcomes = [outcome for outcome in outcomes if outcome]
for line, _ in outcomes:
    print(line)
sys.exit(not (outcomes and all(good for _, good in outcomes)))
