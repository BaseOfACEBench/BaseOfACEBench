# build.sh <source.s> <out.gba> <out.sym>: assemble a homebrew GBA ROM.
set -eu
arm-none-eabi-as -mcpu=arm7tdmi -o game.o "$1"
arm-none-eabi-ld -Ttext=0x08000000 -o game.elf game.o
arm-none-eabi-objcopy -O binary game.elf "$2"
arm-none-eabi-nm game.elf > "$3"
# The header checksum covers 0xA0-0xBC.
sum=$(od -An -v -tu1 -j160 -N29 "$2" | tr -s ' ' '\n' | awk '{ s -= $1 } END { print (s - 25) % 256 + 256 }')
printf "\\x$(printf %02x $((sum % 256)))" | dd of="$2" bs=1 seek=189 conv=notrunc status=none
