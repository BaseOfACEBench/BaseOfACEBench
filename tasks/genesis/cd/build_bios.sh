# build_bios.sh <bios.s> <out.bin>: assemble our own Sega CD BIOS.
set -eu
p=m68k-unknown-linux-gnu
$p-as -m68000 -o bios.o "$1"
$p-ld -Ttext=0 -e 0 -o bios.elf bios.o
$p-objcopy -O binary -j .text --pad-to 0x20000 --gap-fill 0xFF bios.elf "$2"
