# build.sh <source.s> <address> <out.bin> <out.sym>: assemble a program for the Saturn's processors.
set -eu
p=sh-elf
$p-as --big --isa=sh2 -o program.o "$1"
$p-ld -Ttext="$2" -e "$2" -o program.elf program.o
$p-objcopy -O binary -j .text program.elf "$3"
$p-nm program.elf > "$4"
