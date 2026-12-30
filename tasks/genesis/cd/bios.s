| A tiny open replacement for the Sega CD's BIOS. It has none of the routines that commercial games call, and shows
| nothing. It loads the start of the disc and runs it, as the real one does.
|
| Both processors run parts of this. The first copies the second one's program to its RAM. That reads sectors from the
| drive to the RAM that they share. Then the first one copies the disc's first program to $FF0000 and jumps to it.

    .equ SECTORS, 8

| The first processor's view of the CD's hardware.
    .equ MAIN_CONTROL, 0xA12001     | Bit 0 lets the second processor run, bit 1 stops it to give us its RAM.
    .equ MAIN_MEMORY, 0xA12003      | Bit 0: the shared RAM is ours. Bit 1 gives it away. Bits 6-7: the part of its RAM.
    .equ MAIN_FLAGS, 0xA1200F       | What the second processor says.
    .equ ITS_RAM, 0x020000
    .equ SHARED, 0x200000

    .text
    .global _start
_start:
    .long 0x00FFFD00, start
    .rept 62
    .long unexpected
    .endr
    .ascii "SEGA GENESIS    "
    .ascii "(C)ACE  2026.DEC"
    .ascii "OPEN CD LOADER                                  "
    .ascii "OPEN CD LOADER                                  "
    .ascii "BR 00000000-00"
    .word 0
    .space 0x200 - (. - _start), 0x20

unexpected:
    bra.s unexpected

start:
    move.w #0x2700, %sr
    lea MAIN_CONTROL, %a0
    move.b #3, (%a0)
1:  btst #1, (%a0)
    beq.s 1b
    move.b #2, (%a0)
    move.b #0, MAIN_MEMORY
    lea second(%pc), %a1
    lea ITS_RAM, %a2
    move.w #(second_end - second) / 2 - 1, %d0
2:  move.w (%a1)+, (%a2)+
    dbra %d0, 2b
    move.b #2, MAIN_MEMORY          | Give it the shared RAM.
    move.b #1, (%a0)
3:  tst.b MAIN_FLAGS
    beq.s 3b
4:  btst #0, MAIN_MEMORY
    beq.s 4b

    | The disc says how much there is after its first sector.
    lea SHARED + 0x200, %a1
    move.l SHARED + 0x34, %d0
    addi.l #0x600, %d0
    lsr.l #1, %d0
    subq.w #1, %d0
    lea 0xFF0000, %a2
5:  move.w (%a1)+, (%a2)+
    dbra %d0, 5b
    jmp 0xFF0000

| The second processor's program, for address 0.
second:
    .long 0x5000, entry - second
    .rept 30
    .long stuck - second
    .endr

    .equ REGS, 0xFF8000
    .equ TARGET, 4                  | Where the decoder's data goes. Bit 7 says that all of it did.
    .equ CDC_ADDRESS, 5             | Which of the decoder's registers is next. It counts up by itself.
    .equ CDC_DATA, 7
    .equ DMA_ADDRESS, 0x0A
    .equ FLAGS, 0x0F
    .equ DRIVE_CONTROL, 0x37
    .equ COMMAND, 0x42

stuck:
    bra.s stuck

entry:
    move.w #0x2700, %sr
    lea REGS, %a5
    move.b #4, DRIVE_CONTROL(%a5)   | Talk to the drive.
    move.b #15, CDC_ADDRESS(%a5)
    move.b #0, CDC_DATA(%a5)        | Reset the decoder.
    move.b #1, CDC_ADDRESS(%a5)
    move.b #0x22, CDC_DATA(%a5)     | Let data out, and note each sector.
    move.b #10, CDC_ADDRESS(%a5)
    move.b #0x84, CDC_DATA(%a5)     | Decode, and write to its buffer.

    | Play from sector 0, which is at 2 seconds.
    lea play(%pc), %a0
    bsr.w send

    moveq #0, %d6                   | The next sector
    moveq #0, %d5                   | Where it goes, in units of 8 bytes
sector:
    move.b #15, CDC_ADDRESS(%a5)
    tst.b CDC_DATA(%a5)
    bmi.s sector                    | Nothing new yet.
    move.b #4, CDC_ADDRESS(%a5)
    move.b CDC_DATA(%a5), %d0       | Its place on the disc
    lsl.w #8, %d0
    move.b CDC_DATA(%a5), %d0
    swap %d0
    move.b CDC_DATA(%a5), %d0
    lsl.w #8, %d0
    move.b CDC_DATA(%a5), %d0       | and its mode
    move.l %d6, %d1
    lsl.w #8, %d1
    addi.l #0x00020001, %d1
    cmp.l %d1, %d0
    bne.s sector

    move.b CDC_DATA(%a5), %d2       | Where in the buffer it is
    move.b CDC_DATA(%a5), %d3
    lsl.w #8, %d3
    move.b %d2, %d3
    addq.w #4, %d3                  | after its header
    move.b #7, TARGET(%a5)          | To the shared RAM
    move.b #2, CDC_ADDRESS(%a5)
    move.b #0xFF, CDC_DATA(%a5)     | 2048 bytes
    move.b #0x07, CDC_DATA(%a5)
    move.b %d3, CDC_DATA(%a5)
    lsr.w #8, %d3
    move.b %d3, CDC_DATA(%a5)
    move.w %d5, DMA_ADDRESS(%a5)
    move.b #0, CDC_DATA(%a5)        | Go
1:  tst.b TARGET(%a5)
    bpl.s 1b
    move.b #0, CDC_DATA(%a5)        | Seen
    addi.w #2048 / 8, %d5
    addq.w #1, %d6
    cmpi.w #SECTORS, %d6
    bne.w sector

    lea pause(%pc), %a0
    bsr.w send
    bset #0, 3(%a5)                 | Give the shared RAM to the first processor.
    move.b #1, FLAGS(%a5)
done:
    bra.s done

| Send the drive 5 words. The last one has a checksum.
send:
    lea COMMAND(%a5), %a1
    moveq #4, %d0
1:  move.w (%a0)+, (%a1)+
    dbra %d0, 1b
    rts
play:
    .byte 3, 0, 0, 0, 0, 2, 0, 0, 0, ~(3 + 2) & 15
pause:
    .byte 6, 0, 0, 0, 0, 0, 0, 0, 0, ~6 & 15
    .even
second_end:
