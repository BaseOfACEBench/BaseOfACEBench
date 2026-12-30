| Overrun for the Genesis: a tiny "input recorder" with one planted bug.
|
| Press START to record. Every frame, the 8 held buttons are stored as one byte.
| Press A on its own to finish, which calls the "on done" routine.
| Bug: record never checks the index against COMBO_LEN, so a long recording
| overwrites on_done, which sits directly after the buffer.
|
| With CD defined, this is a program on a Sega CD disc, which runs in work RAM.

    .equ COMBO_LEN, 64
    .equ KEY_A, 0x40
    .equ KEY_START_BIT, 7
    .equ state, 0xFF0000
    .equ index, 0xFF0004
    .equ combo, 0xFF0100
    .equ on_done, combo + COMBO_LEN
    .equ VDP_DATA, 0xC00000
    .equ VDP_CTRL, 0xC00004
    .equ PAD_DATA, 0xA10003
    .equ PAD_CTRL, 0xA10009

    .text
    .global _start, wait_frame
_start:
.ifndef CD
    .long 0x00FFFE00, start
    .rept 62
    .long unexpected
    .endr
    .ascii "SEGA GENESIS    "
    .ascii "(C)ACE  2026.DEC"
    .ascii "OVERRUN                                         "
    .ascii "OVERRUN                                         "
    .ascii "GM 00000000-00"
    .word 0
    .ascii "J               "
    .long 0, 0x1FFFF, 0xFF0000, 0xFFFFFF
    .space 0x1F0 - (. - _start), 0x20
    .ascii "JUE             "

unexpected:
    bra.s unexpected
.endif

start:
    move.w #0x2700, %sr
    move.b 0xA10001, %d0      | Consoles with a boot ROM lock the video chip.
    andi.b #0x0F, %d0
    beq.s 1f
    move.l #0x53454741, 0xA14000
1:  move.b #0x40, PAD_CTRL
    lea vdp_setup(%pc), %a0
    moveq #(vdp_setup_end - vdp_setup) / 2 - 1, %d0
2:  move.w (%a0)+, VDP_CTRL
    dbra %d0, 2b
    bsr reset_game
loop:
    bsr wait_frame
    movea.l state, %a0
    jsr (%a0)
    bra.s loop

| Display on, 320 columns, no interrupts. All of video memory is blank, so the
| screen shows one colour.
vdp_setup:
    .word 0x8004, 0x8144, 0x8230, 0x8407, 0x857E, 0x8700, 0x8C81, 0x8D3F, 0x8F02, 0x9001
vdp_setup_end:

reset_game:
    move.l #idle, state
    move.l #celebrate, on_done
    move.w #0x0888, %d1
set_colour:
    move.l #0xC0000000, VDP_CTRL
    move.w %d1, VDP_DATA
    rts

| Waits for the next vertical blank and returns the held buttons in d0, as
| START A C B right left down up. Changes d1 and a0.
wait_frame:
    lea VDP_CTRL, %a0
1:  move.w (%a0), %d0
    btst #3, %d0
    bne.s 1b
2:  move.w (%a0), %d0
    btst #3, %d0
    beq.s 2b
    lea PAD_DATA, %a0
    move.b #0x40, (%a0)
    nop
    nop
    move.b (%a0), %d0
    move.b #0, (%a0)
    nop
    nop
    move.b (%a0), %d1
    andi.b #0x3F, %d0
    lsl.b #2, %d1
    andi.b #0xC0, %d1
    or.b %d1, %d0
    not.b %d0
    rts

idle:
    btst #KEY_START_BIT, %d0
    beq.s 1f
    clr.w index
    move.l #record, state
    move.w #0x000E, %d1
    bra.s set_colour
1:  rts

record:
    cmpi.b #KEY_A, %d0
    beq.s done
    move.w index, %d1
    addq.w #1, index
    lea combo, %a0
    move.b %d0, (%a0, %d1.w)
    rts
done:
    movea.l on_done, %a0
    jmp (%a0)

celebrate:
    moveq #29, %d2
1:  bsr wait_frame
    move.w %d2, %d1
    andi.w #0x000E, %d1
    lsl.w #4, %d1
    bsr set_colour
    dbra %d2, 1b
    bra reset_game
