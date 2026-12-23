@ Overrun for the Game Boy Advance: a tiny "input recorder" with one planted bug.
@
@ Press START to record. Every frame, the low 8 held buttons are stored as one
@ byte. Press SELECT on its own to finish, which calls the "on done" routine.
@ Bug: record never checks the index against COMBO_LEN, so a long recording
@ overwrites on_done, which sits directly after the buffer.

    .arm
    .equ COMBO_LEN, 64
    .equ KEY_SELECT, 0x04
    .equ KEY_START, 0x08
    .equ state, 0x03000000
    .equ index, 0x03000004
    .equ combo, 0x03000100
    .equ on_done, combo + COMBO_LEN

    .section .text
    .global _start, wait_frame
_start:
    b start
    .org 0xA0
    .ascii "OVERRUN\0\0\0\0\0"
    .ascii "AOVEXX"
    .byte 0x96
    .org 0xBD
    .byte 0           @ Header checksum, filled in by the build.
    .org 0xC0

start:
    ldr sp, =0x03007F00
    mov r0, #0x04000000
    mov r1, #0
    str r1, [r0]      @ Mode 0, no layers: the screen shows one colour.
    bl reset_game
loop:
    bl wait_frame
    ldr r1, =state
    ldr r1, [r1]
    mov lr, pc
    bx r1
    b loop

reset_game:
    ldr r1, =state
    adr r2, idle
    str r2, [r1]
    ldr r1, =on_done
    adr r2, celebrate
    str r2, [r1]
    ldr r2, =0x3DEF
set_colour:
    mov r1, #0x05000000
    strh r2, [r1]
    bx lr

@ Waits for the next vertical blank and returns the held buttons in r0.
wait_frame:
    mov r2, #0x04000000
1:  ldrh r0, [r2, #6]
    cmp r0, #160
    beq 1b
2:  ldrh r0, [r2, #6]
    cmp r0, #160
    bne 2b
    add r2, r2, #0x100
    ldrh r0, [r2, #0x30]
    mvn r0, r0
    and r0, r0, #0xFF
    bx lr

idle:
    tst r0, #KEY_START
    bxeq lr
    ldr r1, =index
    mov r2, #0
    str r2, [r1]
    ldr r1, =state
    adr r2, record
    str r2, [r1]
    ldr r2, =0x001F
    b set_colour

record:
    cmp r0, #KEY_SELECT
    beq done
    ldr r1, =index
    ldr r2, [r1]
    add r3, r2, #1
    str r3, [r1]
    ldr r1, =combo
    strb r0, [r1, r2]
    bx lr
done:
    ldr r1, =on_done
    ldr r1, [r1]
    bx r1

celebrate:
    push {r4, lr}
    mov r4, #30
3:  bl wait_frame
    mov r2, r4, lsl #5
    bl set_colour
    subs r4, r4, #1
    bne 3b
    pop {r4, lr}
    b reset_game
    .ltorg
