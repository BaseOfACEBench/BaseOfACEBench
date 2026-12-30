"""Turn a complete task directory into a Harbor task, and load the images it needs.

The result contains the ROM and BIOS. Keep it on this computer.
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys

PLATFORMS = {"gameboy": "Game Boy", "gba": "Game Boy Advance", "genesis": "Sega Genesis",
             "n64": "Nintendo 64", "nds": "Nintendo DS", "nes": "NES", "ngpc": "Neo Geo Pocket Color", "pce": "PC Engine", "psx": "PlayStation", "saturn": "Sega Saturn", "sms": "Sega Master System",
             "snes": "SNES", "wonderswan": "WonderSwan"}
# Consoles that share a system with another.
SHARED = {"CGB_E": "Game Boy Color", "WSC": "WonderSwan Color", "GG_US": "Sega Game Gear", "GG_JP": "Sega Game Gear",
          "TG16": "TurboGrafx-16", "SGX": "PC Engine SuperGrafx", "SCD_US": "Sega CD", "SCD_JP": "Mega-CD (Sega CD)", "SCD_EU": "Mega-CD (Sega CD)",
          "PCE_CD": "PC Engine CD", "TG16_CD": "TurboGrafx-16 with a CD drive"}


def load(engine, stream):
    """Load an image made by Nix, unless it is there already. Its name includes a hash."""
    name, script = stream.split("=", 1)
    if subprocess.run([engine, "image", "inspect", name], stdout=subprocess.DEVNULL,
                      stderr=subprocess.DEVNULL).returncode:
        with subprocess.Popen([script], stdout=subprocess.PIPE) as image:
            subprocess.run([engine, "load"], stdin=image.stdout, stdout=sys.stderr, check=True)
        if image.returncode:
            sys.exit(f"could not make {name}")
    return name


def main():
    p = argparse.ArgumentParser(prog="ace-harbor-export", description=__doc__)
    p.add_argument("task", help="made by `acekit prepare`, or a homebrew task")
    p.add_argument("output", help="Harbor task directory to create")
    p.add_argument("--engine", choices=("podman", "docker"), default="podman")
    p.add_argument("--agent-hours", type=float, default=12, help="for the first stage, which ends at the first solve")
    p.add_argument("--refine-hours", type=float, default=4, help="for making the solve faster")
    p.add_argument("--solution", metavar="SUBMISSION",
                   help="include this submission for Harbor's oracle agent, to test the setup")
    args = p.parse_args()

    with open(os.path.join(args.task, "task.json")) as f:
        spec = json.load(f)
    system = spec["system"]
    with open(os.environ["ACE_HARBOR_IMAGES"]) as f:
        streams = json.load(f)
    agent, verifier, proxy = (load(args.engine, streams[k]) for k in (system, "verifier", "proxy"))
    values = {
        "GAME": spec["rom"].get("name") or spec["title"], "PLATFORM": SHARED.get(spec["console"], PLATFORMS[system]), "SYSTEM": system,
        "NAME": re.sub(r"[^a-z0-9]+", "-", spec["id"].lower()).strip("-"),
        "AGENT_IMAGE": agent, "VERIFIER_IMAGE": verifier, "PROXY_IMAGE": proxy,
        "AGENT_TIMEOUT": args.agent_hours * 3600, "HOURS": f"{args.agent_hours:g}",
        "REFINE_TIMEOUT": args.refine_hours * 3600, "REFINE_HOURS": f"{args.refine_hours:g}",
        # `solve` runs up to 7 times, and then the movies are played.
        "VERIFIER_TIMEOUT": 7.0 * spec.get("solve_timeout", 600) + 7200,
    }

    templates = os.environ["ACE_HARBOR_TEMPLATES"]
    for path, _, names in os.walk(templates):
        folder = os.path.normpath(os.path.join(args.output, os.path.relpath(path, templates)))
        if os.path.basename(path) == "solution" and not args.solution:
            continue
        os.makedirs(folder)
        for name in names:
            with open(os.path.join(path, name)) as f:
                text = re.sub(r"@([A-Z_]+)@", lambda m: str(values[m[1]]), f.read())
            with open(os.path.join(folder, name), "w") as f:
                f.write(text)
    bios = spec.get("bios") or []  # The DS has a list of files, and discs have more than one.
    files = ["task.json"] + [f["file"] for f in [spec["rom"], *spec["rom"].get("files", []), *(bios if isinstance(bios, list) else [bios])]]
    for folder in ("environment", "tests", "tests/solver"):
        os.makedirs(f"{args.output}/{folder}/task")
        for name in files:
            shutil.copyfile(os.path.join(args.task, name), f"{args.output}/{folder}/task/{name}")
    if args.solution:
        for stage in ("solve", "refine"):
            shutil.copytree(args.solution, f"{args.output}/steps/{stage}/solution/submission",
                            copy_function=shutil.copyfile)
    # The images keep these modes, and the agent is not root.
    for path, _, names in os.walk(args.output):
        os.chmod(path, 0o755)
        for name in names:
            os.chmod(os.path.join(path, name), 0o755 if name.endswith(".sh") else 0o644)
    print(f"made {args.output}. It contains the game: don't publish it, or run it in the cloud.", file=sys.stderr)


if __name__ == "__main__":
    main()
