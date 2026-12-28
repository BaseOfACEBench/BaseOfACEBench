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
            lines[52] = lines[52][:group] + lines[52][group:].replace(".", button, 1)
            text = "".join(lines)
        dst.writestr(name, text)
