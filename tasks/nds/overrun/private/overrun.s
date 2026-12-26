@ Overrun for the Nintendo DS: a tiny "input recorder" with one planted bug.
@
@ Press START to record. Every frame, the low 8 held buttons are stored as one
@ byte. Press SELECT on its own to finish, which calls the "on done" routine.
@ Bug: record never checks the index against COMBO_LEN, so a long recording
@ overwrites on_done, which sits directly after the buffer.
@
@ The game runs on the ARM9. As in every DS game, only the ARM7 can read the touch
@ screen, X and Y. It leaves them in main RAM, for tests of the emulator library.

    .arm
    .equ COMBO_LEN, 64
    .equ KEY_SELECT, 0x04
    .equ KEY_START, 0x08
    .equ state, 0x02100000
    .equ index, 0x02100004
    .equ combo, 0x02100100
    .equ on_done, combo + COMBO_LEN
    .equ mailbox, 0x02300000

@ The emulator starts the game without the console's checks of logo and checksums,
@ so those stay empty.
    .section .header, "a"
    .ascii "OVERRUN\0\0\0\0\0"
    .ascii "AOVEXX"
    .org 0x20
    .word 0x1000, arm9, arm9, arm9_end - arm9   @ In the file, entry point, in memory, size.
    .word 0x2000, arm7, arm7, arm7_end - arm7
    .org 0x80
    .word 0x4000, 0x4000                        @ Size of the file, and of the header.
    .org 0x200

    .section .arm9, "ax"
    .global wait_frame
arm9:
    mov r0, #0x04000000
    mov r1, #0x10000
    str r1, [r0]      @ Both screens on, without layers: each shows one colour.
    add r0, r0, #0x1000
    str r1, [r0]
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
    add r1, r1, #0x400
    strh r2, [r1]
    bx lr

@ Waits for the next vertical blank and returns the held buttons in r0.
wait_frame:
    mov r2, #0x04000000
1:  ldrh r0, [r2, #6]
    cmp r0, #192
    beq 1b
2:  ldrh r0, [r2, #6]
    cmp r0, #192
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
arm9_end:

    .section .arm7, "ax"
arm7:
    mov r4, #0x04000000
    add r5, r4, #0x1C0      @ The serial bus of the touch screen.
    ldr r6, =mailbox
1:  ldrh r0, [r4, #6]
    cmp r0, #192
    beq 1b
2:  ldrh r0, [r4, #6]
    cmp r0, #192
    bne 2b
    add r0, r4, #0x100
    ldrh r0, [r0, #0x36]    @ X, Y, pen and lid. 0 means pressed.
    strh r0, [r6]
    mov r0, #0xD0           @ Measure across.
    bl measure
    strh r0, [r6, #2]
    mov r0, #0x90           @ Measure down.
    bl measure
    strh r0, [r6, #4]
    b 1b

@ Returns 16 times the pixel in r0.
measure:
    mov r7, lr
    ldr r1, =0x8A01         @ On, touch screen, and more bytes follow.
    strh r1, [r5]
    bl exchange
    mov r0, #0
    bl exchange
    mov r8, r0, lsl #5
    ldr r1, =0x8201         @ The last byte.
    strh r1, [r5]
    mov r0, #0
    bl exchange
    orr r0, r8, r0, lsr #3
    bx r7

exchange:
    strh r0, [r5, #2]
1:  ldrh r1, [r5]
    tst r1, #0x80
    bne 1b
    ldrh r0, [r5, #2]
    and r0, r0, #0xFF
    bx lr
    .ltorg
arm7_end:
