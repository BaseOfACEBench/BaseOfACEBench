# build.sh <source.s> <boot code> <output.z64> <symbols>
# Makes a Nintendo 64 ROM. The boot code is libdragon's, with an empty header before it. It copies 1 MiB from after
# itself to the address in the header, and starts it.
set -e
p=mips-unknown-linux-gnu
$p-as -EB -march=vr4300 -mabi=32 -no-pad-sections -o game.o "$1"
$p-ld -EB -Ttext=0x80000400 -e _start -o game.elf game.o
$p-objcopy -O binary -j .text --pad-to=0x80100400 game.elf program.bin
$p-nm game.elf > "$4"
python3 - "$2" "$3" <<'EOF'
import struct
import sys

with open(sys.argv[1], "rb") as f:
    boot = f.read()[0x40:0x1000]
header = struct.pack(">IIII16x20s7x4sB", 0x80371240, 15, 0x80000400, 0, b"OVERRUN".ljust(20), b"NACE", 0)
with open("program.bin", "rb") as f, open(sys.argv[2], "wb") as out:
    out.write(header + boot + f.read())
EOF
