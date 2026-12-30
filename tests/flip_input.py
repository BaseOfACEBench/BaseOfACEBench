"""Copy a movie, with one more button held on frame 50."""

import sys
import zipfile

with zipfile.ZipFile(sys.argv[1]) as src, zipfile.ZipFile(sys.argv[2], "w") as dst:
    for name in src.namelist():
        text = src.read(name).decode()
        if name == "Input Log.txt":
            lines = text.splitlines(keepends=True)
            # The first button of the last group: Up, or X1 on the WonderSwan.
            button = "1" if b"Platform WSWAN" in src.read("Header.txt") else "U"
            assert button not in lines[52]
            group = lines[52].rindex("|", 0, -2) + 1
            # On the Saturn, the first pad has the second group, and more follow.
            if b"Platform SAT" in src.read("Header.txt"):
                group = lines[52].index("|", 1) + 1
            # On the Nintendo 64, a stick and four columns that we don't use come first.
            group += 16 if b"Platform N64" in src.read("Header.txt") else 0
            lines[52] = lines[52][:group] + lines[52][group:].replace(".", button, 1)
            text = "".join(lines)
        dst.writestr(name, text)
