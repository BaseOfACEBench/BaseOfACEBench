! Overrun for the Saturn: a tiny "input recorder" with one planted bug.
!
! Press R to record. Every frame, 8 buttons are stored as one byte: B, C, A, Start and the directions. Press L to finish,
! which calls the "on done" routine. Bug: record never checks the index against COMBO_LEN, so a long recording overwrites
! on_done, which sits directly after the buffer.

    .equ COMBO_LEN, 64
    .equ joy, 0x06010000            ! What the last wait_frame returned
    .equ color, 0x06010004
    .equ combo, 0x06010100
    .equ on_done, combo + COMBO_LEN

    .text
    .global _start, wait_frame
_start:
    stc sr, r0
    or #0xF0, r0                    ! No interrupts
    ldc r0, sr
    mov.l stack, r15

    ! Read the pad ourselves: its lines 5 and 6 choose which 4 buttons it shows.
    mov.l smpc, r1
    mov #0x60, r0
    mov.b r0, @(0x4, r1)
    mov #1, r0
    mov.b r0, @(0x8, r1)

    ! Only the color behind everything, from the start of the picture's memory.
    mov.l layers, r2
    mov #0, r0
    mov.w r0, @(0, r2)
    mov.l back, r2
    mov.w r0, @(0, r2)
    mov.w r0, @(2, r2)
    mov.w show, r0
    mov.l vdp2, r1
    mov.w r0, @r1

reset_game:
    mov.l celebrate_, r1
    mov.l on_done_, r2
    mov.l r1, @r2
    mov.w blue, r0
    mov.l color_, r1
    mov.w r0, @r1
idle:
    mov.l wait_, r1
    jsr @r1
    nop
    mov.w right, r1
    tst r1, r0
    bt idle
    mov #0x1F, r0                   ! Red
    mov.l color_, r1
    mov.w r0, @r1
    mov.l combo_, r8
record:
    mov.l wait_, r1
    jsr @r1
    nop
    mov.w left, r1
    tst r1, r0
    bf done
    mov.b r0, @r8
    bra record
    add #1, r8
done:
    mov.l on_done_, r1
    mov.l @r1, r1
    jmp @r1
    nop

celebrate:
    mov #30, r8
1:  mov.l wait_, r1
    jsr @r1
    nop
    mov.l color_, r1
    mov.w @r1, r0
    not r0, r0
    mov.w r0, @r1
    dt r8
    bf 1b
    bra reset_game
    nop

show:   .word 0x8000
blue:   .word 0x7C00
left:   .word 0x0800
right:  .word 0x8000
    .align 2
stack:  .long 0x06002000
vdp2:   .long 0x25F80000
layers: .long 0x25F80020
smpc:   .long 0x20100075
back:   .long 0x25F800AC
celebrate_: .long celebrate
on_done_:   .long on_done
color_: .long color
combo_: .long combo
wait_:  .long wait_frame

! Waits for the end of the picture, and returns the buttons in r0: B, C, A, Start, up, down, left and right, then L in
! bit 11, and X, Y, Z and R in the highest ones. Changes r1 to r4.
wait_frame:
    mov.l status, r1
1:  mov.w @r1, r0
    tst #8, r0
    bf 1b
2:  mov.w @r1, r0
    tst #8, r0
    bt 2b
    mov.l color_2, r1
    mov.w @r1, r0
    mov.l memory, r1
    mov.w r0, @r1

    sts pr, r4
    mov.l smpc_2, r1
    mov #0, r3
    bsr four                        ! Z, Y, X and R
    mov #0x00, r2
    bsr four                        ! L, the highest
    mov #0x60, r2
    bsr four                        ! The directions
    mov #0x20, r2
    bsr four                        ! B, C, A and Start
    mov #0x40, r2
    mov.l joy_, r1
    mov.w r3, @r1
    lds r4, pr
    rts
    mov r3, r0

! Put the 4 buttons that r2 asks for into r3, below what it has. The wire has 0 for pressed.
four:
    mov.b r2, @r1
    shll2 r3
    shll2 r3
    mov.b @r1, r0
    not r0, r0
    and #15, r0
    rts
    or r0, r3

    .align 2
status: .long 0x25F80004
memory: .long 0x25E00000
smpc_2: .long 0x20100075
color_2: .long color
joy_:   .long joy
