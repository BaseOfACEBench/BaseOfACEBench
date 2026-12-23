"""Copy a movie, with one more button held on frame 50."""

import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(sys.argv[2], "w") as dst:
    for name in src.namelist():
        text = src.read(name).decode()
        if name == "Input Log.txt":
            lines = text.splitlines(keepends=True)
            assert "U" not in lines[52]
            lines[52] = lines[52].replace(".", "U", 1)
            text = "".join(lines)
        dst.writestr(name, text)
