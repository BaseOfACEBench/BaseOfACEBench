# build.sh <source.s> <out.gen> <out.sym>: assemble a homebrew Genesis ROM.
set -eu
p=m68k-unknown-linux-gnu
$p-as -m68000 -o game.o "$1"
$p-ld -Ttext=0 -o game.elf game.o
$p-objcopy -O binary -j .text --pad-to 0x20000 --gap-fill 0xFF game.elf "$2"
$p-nm game.elf > "$3"
