import io
import json
import tarfile

from acekit.upload import find_solve, request_body
from acekit.video import chapters, compose, parse_info

GOOD = {"method": "It writes past a list.", "credits": ["Someone"]}
SIDECAR = {
    "task": "gba/x", "system": "gba", "title": "Some Game", "emulator": "BizHawk 2.11.1 (mGBA)",
    "rom_name": "Some Game (USA)", "region": "USA", "revision": None, "rom_sha1": "ab" * 20, "bios_sha1": "cd" * 20, "ace_seconds": 9704.2019, "result_correct": True,
    "start_frame": 0, "seconds": 9750, "marks": {"ace_start": 7964.6, "payload_entry": 9677.4},
    "info": GOOD, "graded_on": "2026-12-23", "solved": True, "by": "Someone Else", "video_bytes": 1,
}


def fails(f, *args, **kw):
    try:
        f(*args, **kw)
    except ValueError:
        return
    raise AssertionError(f"accepted {args} {kw}")


assert parse_info(json.dumps(GOOD)) == GOOD
for bad in ({"method": "a <b>"}, {"method": "at 1:23 it runs"}, {"method": ""}, {"method": "x" * 2001},
            {"credits": "me"}, {"credits": [1]},
            {"extra": 1}):
    fails(parse_info, json.dumps(GOOD | bad))
fails(parse_info, "[]")

# The chapter comes 30 seconds before the ACE inputs.
assert chapters(SIDECAR) == [(0, "Power-on"), (7934, "Glitch starts in 30 seconds"), (9704, "Arbitrary code execution")]
# This one sets up from power-on.
assert chapters(SIDECAR | {"marks": {"ace_start": 2.5, "payload_entry": 9677.4}}) == [
    (0, "Power-on"), (9674, "Arbitrary code execution in 30 seconds"), (9704, "Arbitrary code execution")]
# YouTube needs 3 chapters of 10 seconds or more, or it shows none.
assert chapters(SIDECAR | {"marks": {"ace_start": 35, "payload_entry": 36}, "ace_seconds": 38, "seconds": 60}) == []

title, text = compose(SIDECAR, "Claude Opus 5.6", "https://example.com/solve")
assert title == "Some Game (GBA, USA) Any% / ACE TAS in 2:41:44.201", title
assert compose(SIDECAR, "M", world_record=True)[0] == "[WR] " + title
for part in ("Exploit by Claude Opus 5.6.", "Solved on 2026-12-23.", GOOD["method"], "- Someone", "ROM: Some Game (USA)\nRegion: USA\nROM SHA-1: " + "ab" * 20,
             "https://example.com/solve", "0:00 Power-on\n2:12:14 Glitch starts in 30 seconds\n2:41:44 Arbitrary code execution"):
    assert part in text, (part, text)
assert "Solved on 2026-12-22." in compose(SIDECAR, "M", solved_on="2026-12-22")[1]
assert compose(SIDECAR | {"revision": "Rev 1"}, "M")[0].startswith("Some Game (GBA, USA, Rev 1) Any%")
fails(compose, SIDECAR, "M", solved_on="yesterday")
fails(compose, SIDECAR | {"result_correct": False}, "M")
compose(SIDECAR | {"result_correct": None}, "M")  # A show-off payload has no expected result.
fails(compose, SIDECAR | {"solved": False}, "M")
fails(compose, SIDECAR | {"ace_seconds": None}, "M")
assert "Exploit by Someone Else." in compose(SIDECAR)[1]
fails(compose, SIDECAR | {"title": "x" * 100}, "M")

status = request_body(title, text, SIDECAR, "private")["status"]
assert status == {"privacyStatus": "private", "selfDeclaredMadeForKids": False}
print("ok")


def archive(**solves):
    """A solves repo as GitHub packs it. Each solve is (ROM SHA-1, time)."""
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w:gz") as tar:
        def put(name, value):
            data = json.dumps(value).encode()
            member = tarfile.TarInfo(f"solves-main/{name}")
            member.size = len(data)
            tar.addfile(member, io.BytesIO(data))
        put("README.md", "")
        for name, (rom, seconds) in solves.items():
            put(f"gba/some-game/{name}/task.json", {"rom": {"sha1": rom}})
            put(f"gba/some-game/{name}/solve.json", {"ace_seconds": seconds})
            put(f"gba/some-game/{name}/showoff/solve.json", {"ace_seconds": seconds})
    return out.getvalue()


ROM, TIME = SIDECAR["rom_sha1"], SIDECAR["ace_seconds"]
assert find_solve(archive(slower=(ROM, TIME + 1), right=(ROM.upper(), TIME), other=("ef" * 20, TIME)),
                  SIDECAR) == "gba/some-game/right"
fails(find_solve, archive(), SIDECAR)
fails(find_solve, archive(slower=(ROM, TIME + 1), other=("ef" * 20, TIME)), SIDECAR)
fails(find_solve, archive(one=(ROM, TIME), two=(ROM, TIME)), SIDECAR)
