! A tiny open replacement for the Saturn's BIOS. It has none of the routines that commercial games call, and shows
! nothing. It loads the start of the disc to $06002000 and runs it from there, as the real one does, but it doesn't check
! that the disc is genuine.

    .equ SECTORS, 16

    .text
    .global _start
_start:
    .long 0x20000000 + start, 0x06002000    ! Power
    .long 0x20000000 + start, 0x06002000    ! Reset
    .rept 124
    .long stuck
    .endr

stuck:
    bra stuck
    nop

start:
    mov #-1, r0
    extu.b r0, r0
    and #0xF0, r0
    ldc r0, sr                      ! No interrupts

    ! How the processor reaches its fast RAM.
    mov.l memory_setup, r1
    mov.l memory_registers, r2
    mov #7, r3
1:  mov.l @r1+, r0
    mov.l r0, @r2
    dt r3
    bf/s 1b
    add #4, r2

    mov.l drive, r8
    mov.l send_, r9
    mov.l disc, r10
    mov #60, r11
wait:                               ! The drive needs a while to read what tracks there are.
    mov.l long_time, r0
2:  dt r0
    bf 2b
    dt r11
    bf wait

    mov.l table, r11                ! Commands, until one is 0.
next:
    mov.l @r11, r0
    tst r0, r0
    bt play
    jsr @r9
    mov r11, r12
    add #8, r11
    ! Some take longer than others. After that of the disc's kind, nothing arrives before that is known.
    mov.l long_time, r0
3:  dt r0
    bf 3b
    bra next
    nop

play:
    ! Is it known yet?
    mov.l ask_kind, r12
    jsr @r9
    nop
    mov.w @(0x4, r8), r0
    extu.w r0, r0
    tst r0, r0
    bt play
    mov #8, r1                      ! It refuses to say while it looks, and answers with $FFFF.
    cmp/ge r1, r0
    bt play
    mov.l connect, r12              ! Finding that out ended the drive's connection.
    jsr @r9
    nop
    mov.l play_, r12
    jsr @r9
    nop

arrived:
    mov.l ask_count, r12
    jsr @r9
    nop
    mov.w @(0xC, r8), r0
    mov #SECTORS, r1
    cmp/ge r1, r0
    bf arrived

    mov.l get, r12
    jsr @r9
    nop
    mov.l events, r1
4:  mov.w @r1, r0
    tst #2, r0                      ! The data is ready.
    bt 4b
    mov.l data, r1
    mov.l size, r3
    mov r10, r2
5:  mov.w @r1, r0
    mov.w r0, @r2
    dt r3
    bf/s 5b
    add #2, r2
    mov.l end, r12
    jsr @r9
    nop

    mov.w entry, r0
    add r10, r0
    jmp @r0
    nop
entry:
    .word 0x100

! Give the drive the 4 words at r12, and wait until it has answered. Changes r0 to r2.
send:
    mov.l events, r1
    mov #-2, r0
    mov.w r0, @r1                   ! Forget the last answer.
    mov.w @(0, r12), r0
    mov.w r0, @(0, r8)
    mov.w @(2, r12), r0
    mov.w r0, @(4, r8)
    mov.w @(4, r12), r0
    mov.w r0, @(8, r8)
    mov.w @(6, r12), r0
    mov.w r0, @(0xC, r8)
6:  mov.w @r1, r0
    tst #1, r0
    bt 6b
    rts
    nop

    .align 2
memory_setup:                       ! What the real one sets, from Sega's hardware manual.
    .long 0xA55A03F0, 0xA55A00FC, 0xA55A5555, 0xA55A0070, 0xA55A0078, 0xA55A0000, 0xA55A0036
memory_registers: .long 0xFFFFFFE0
long_time:  .long 200000
drive:      .long 0x25890018        ! Its 4 registers for commands and answers, 4 bytes apart.
events:     .long 0x25890008
data:       .long 0x25898000
disc:       .long 0x06002000
size:       .long SECTORS * 1024
send_:      .long send
table:      .long commands
ask_kind:   .long kind
play_:      .long from_start
ask_count:  .long count
connect:    .long to_buffer
get:        .long take
end:        .long finish

commands:
    .word 0x4800, 0, 0, 0           ! Forget all sectors.
    .word 0x4800 | 0xF0, 0, 0, 0    ! And how they were sorted.
    .word 0x6000, 0, 0, 0           ! Sectors have 2048 bytes.
    .word 0xE000, 0, 0, 0           ! What kind of disc is this?
    .long 0
kind:
    .word 0xE100, 0, 0, 0
to_buffer:
    .word 0x3000, 0, 0, 0           ! Sectors go to buffer 0.
from_start:
    .word 0x1080, 150, 0x0080, SECTORS
count:
    .word 0x5100, 0, 0, 0
take:
    .word 0x6300, 0, 0, SECTORS
finish:
    .word 0x0600, 0, 0, 0
