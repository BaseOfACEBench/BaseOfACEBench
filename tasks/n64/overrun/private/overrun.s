# Overrun for the Nintendo 64: a tiny "input recorder" with one planted bug.
#
# Press START to record. Every frame, the stick's place across is stored as one byte.
# Press Z to finish, which calls the "on done" routine.
# Bug: record never checks the index against COMBO_LEN, so a long recording
# overwrites on_done, which sits directly after the buffer.
#
# The buffer is used through 0xA0000000, without the CPU's caches, as games do with memory
# that they share with other chips.

    .equ COMBO_LEN, 64
    .equ Z, 0x2000
    .equ START, 0x1000
    .equ state, 0x80200000
    .equ index, 0x80200004
    .equ pads, 0xA0200010        # What both pads sent, 4 bytes each. Only for tests.
    .equ sum, 0xA0200018         # Of all that the pads ever sent. Only for tests.
    .equ combo, 0xA0200100
    .equ on_done, combo + COMBO_LEN
    .equ message, 0xA0200200     # To and from the pads, 64 bytes.
    .equ picture, 0xA0300000
    .equ PICTURE_WORDS, 320 * 240 / 2

    .equ MI_INTERRUPT, 0xA4300008
    .equ VI, 0xA4400000
    .equ VI_CURRENT, 0xA4400010
    .equ SI_ADDRESS, 0xA4800000
    .equ SI_READ, 0xA4800004
    .equ SI_WRITE, 0xA4800010
    .equ SI_STATUS, 0xA4800018
    .equ PIF_RAM, 0x1FC007C0
    .equ PIF_DONE, 0xBFC007FC

    .text
    .set noat
    .set at=$k0
    .global _start, wait_frame
_start:
    mtc0 $zero, $12              # Interrupts off.
    li $t0, 8                    # Tell the boot chip that the game runs. It stops the CPU after 5 seconds without this.
    sw $t0, PIF_DONE
1:  lw $t0, SI_STATUS
    andi $t0, 3
    bnez $t0, 1b
    jal reset_game
    la $t0, video
    la $t1, VI
    li $t2, 14
1:  lw $t3, 0($t0)
    sw $t3, 0($t1)
    addiu $t0, 4
    addiu $t1, 4
    addiu $t2, -1
    bnez $t2, 1b
loop:
    jal wait_frame
    lw $t0, state
    jalr $t0
    b loop

# 320x240 with 16-bit colours. The screen shows one colour.
    .balign 4
video:
    .word 0x3202, picture & 0x1FFFFFFF, 320, 2, 0, 0x03E52239, 525, 0x0C15, 0x0C150C15, 0x006C02EC
    .word 0x002501FF, 0x000E0204, 0x0200, 0x0400

reset_game:
    la $t0, idle
    sw $t0, state
    la $t0, celebrate
    sw $t0, on_done
    li $a0, 0x84218421
set_colour:                      # To a0, which has it twice. Changes t0 and t1.
    la $t0, picture
    li $t1, PICTURE_WORDS
1:  sw $a0, 0($t0)
    addiu $t0, 4
    addiu $t1, -1
    bnez $t1, 1b
    jr $ra

# Waits for the next picture, and returns the pad's buttons in v1 and its stick's place across in v0.
# Changes t0 to t5.
wait_frame:
    move $t5, $ra
1:  lw $t0, MI_INTERRUPT
    andi $t0, 8
    beqz $t0, 1b
    sw $zero, VI_CURRENT
    la $t0, message              # Ask both pads.
    la $t1, ask
    li $t2, 16
1:  lw $t3, 0($t1)
    sw $t3, 0($t0)
    addiu $t0, 4
    addiu $t1, 4
    addiu $t2, -1
    bnez $t2, 1b
    la $t4, SI_WRITE
    jal transfer
    la $t4, SI_READ
    jal transfer
    lw $t0, message + 4
    lw $t1, message + 12
    sw $t0, pads
    sw $t1, pads + 4
    lw $t2, sum
    srl $t3, $t2, 31
    sll $t2, $t2, 1
    or $t2, $t3
    addu $t2, $t0
    xor $t2, $t1
    sw $t2, sum
    srl $v1, $t0, 16
    srl $v0, $t0, 8
    andi $v0, 0xFF
    jr $t5

transfer:                        # Between the message and the pads' chip, in the direction t4.
    li $t0, message & 0x1FFFFFFF
    sw $t0, SI_ADDRESS
    li $t0, PIF_RAM
    sw $t0, 0($t4)
1:  lw $t0, SI_STATUS
    andi $t0, 3
    bnez $t0, 1b
    sw $zero, SI_STATUS
    jr $ra

    .balign 4
ask:
    .word 0xFF010401, 0xFFFFFFFF, 0xFF010401, 0xFFFFFFFF, 0xFE000000, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1

idle:
    andi $t0, $v1, START
    beqz $t0, 1f
    sw $zero, index
    la $t0, record
    sw $t0, state
    li $a0, 0xF801F801
    b set_colour
1:  jr $ra

record:
    andi $t0, $v1, Z
    bnez $t0, done
    lw $t0, index
    addiu $t1, $t0, 1
    sw $t1, index
    la $t1, combo
    addu $t1, $t0
    sb $v0, 0($t1)
    jr $ra
done:
    lw $t0, on_done
    jr $t0

celebrate:
    li $s0, 30
1:  jal wait_frame
    sll $a0, $s0, 6
    ori $a0, 1
    sll $t0, $a0, 16
    or $a0, $t0
    jal set_colour
    addiu $s0, -1
    bnez $s0, 1b
    la $ra, loop
    b reset_game
