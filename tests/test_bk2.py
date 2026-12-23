import io
import json
import zipfile

from acekit.bk2 import POWER, InvalidMovie, read_movie, write_movie

ROM = b"rom"
MASKS = [0, 1, 2, 4, 8, 16, 32, 64, 128, 255, POWER, POWER | 255]

buf = io.BytesIO()
write_movie(buf, MASKS, ROM)
good = buf.getvalue()
assert read_movie(good, ROM, "DMG_B", 100) == MASKS


def edit(name, change):
    """Rebuild the movie with one file changed (or added, if `change` is bytes)."""
    out = io.BytesIO()
    with zipfile.ZipFile(io.BytesIO(good)) as src, zipfile.ZipFile(out, "w") as dst:
        for n in src.namelist():
            text = src.read(n).decode()
            dst.writestr(n, change(text) if n == name else text)
    return out.getvalue()


def sync(**kw):
    def change(text):
        d = json.loads(text)
        d["o"].update(kw)
        return json.dumps(d)
    return edit("SyncSettings.json", change)


bad = {
    "savestate": edit("Header.txt", lambda t: t + "StartsFromSavestate True\n"),
    "save RAM": edit("Header.txt", lambda t: t + "StartsFromSaveRam true\n"),
    "duplicate header": edit("Header.txt", lambda t: t + "Core SameBoy\n"),
    "other core": edit("Header.txt", lambda t: t.replace("SameBoy", "Gambatte")),
    "other console": sync(ConsoleMode=0x205),
    "official BIOS": sync(EnableBIOS=True),
    "real-time clock": sync(UseRealTime=True),
    "unknown setting": sync(Surprise=1),
    "reordered buttons": edit("Input Log.txt", lambda t: t.replace("#Up|Down|", "#Down|Up|")),
    "wrong column": edit("Input Log.txt", lambda t: t.replace("|U........|", "|D........|")),
    "no log key": edit("Input Log.txt", lambda t: t.replace("LogKey:", "Other:")),
    "not a zip": b"PK\x03\x04garbage",
    "empty": b"",
}
for name, movie in bad.items():
    try:
        read_movie(movie, ROM, "DMG_B", 100)
    except InvalidMovie:
        continue
    raise AssertionError(f"accepted: {name}")
for args in ((good, b"other rom", "DMG_B", 100), (good, ROM, "DMG_B", len(MASKS) - 1)):
    try:
        read_movie(*args)
    except InvalidMovie:
        continue
    raise AssertionError("accepted wrong ROM or too many frames")
print("bk2 rules hold")
