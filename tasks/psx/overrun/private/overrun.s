# Overrun for the PlayStation: a tiny "input recorder" with one planted bug.
#
# Press START to record. Every frame, the buttons on the right and the shoulders are
# stored as one byte. Press SELECT to finish, which calls the "on done" routine.
# Bug: record never checks the index against COMBO_LEN, so a long recording
# overwrites on_done, which sits directly after the buffer.

    .equ COMBO_LEN, 64
    .equ SELECT, 0x01
    .equ START, 0x08
    .equ state, 0x80020000
    .equ index, 0x80020004
    .equ sticks, 0x80020010      # Right x and y, then left x and y. Only for tests.
    .equ combo, 0x80020100
    .equ on_done, combo + COMBO_LEN

    .equ PAD_DATA, 0x1F801040
    .equ PAD_STATUS, 0x1F801044
    .equ PAD_MODE, 0x1F801048
    .equ PAD_CTRL, 0x1F80104A
    .equ PAD_BAUD, 0x1F80104E
    .equ IRQ_STATUS, 0x1F801070
    .equ IRQ_MASK, 0x1F801074
    .equ GPU_DATA, 0x1F801810
    .equ GPU_CTRL, 0x1F801814

    .text
    .set noat
    .set at=$k0
    .global _start, wait_frame
_start:
    sw $zero, IRQ_MASK
    li $t0, 0x40                 # Reset the pad's port, then set its speed.
    sh $t0, PAD_CTRL
    li $t0, 0x88
    sh $t0, PAD_BAUD
    li $t0, 0x0D
    sh $t0, PAD_MODE
    la $t0, gpu_setup
    la $t1, gpu_setup_end
1:  lw $t2, 0($t0)
    addiu $t0, 4
    sw $t2, GPU_CTRL
    bne $t0, $t1, 1b
    jal reset_game
loop:
    jal wait_frame
    lw $t0, state
    jalr $t0
    b loop

# 320x240 from the start of video memory. The screen shows one colour.
gpu_setup:
    .word 0x00000000, 0x05000000, 0x06C60260, 0x07040010, 0x08000001, 0x03000000
gpu_setup_end:

reset_game:
    la $t0, idle
    sw $t0, state
    la $t0, celebrate
    sw $t0, on_done
    li $a0, 0x808080
set_colour:                      # To a0. Changes t0.
    li $t0, 0x02000000
    or $t0, $a0
    sw $t0, GPU_DATA
    sw $zero, GPU_DATA
    li $t0, 0x00F00140
    sw $t0, GPU_DATA
    jr $ra

# Waits for the next vertical blank and returns the held buttons: in v0 square cross
# circle triangle R1 L1 R2 L2, and in v1 left down right up START - - SELECT.
# In analog mode, also stores the sticks. Changes t0 to t7.
wait_frame:
    move $t5, $ra
    li $t0, ~1
    sw $t0, IRQ_STATUS
1:  lw $t0, IRQ_STATUS
    andi $t0, 1
    beqz $t0, 1b
    lbu $t0, PAD_DATA            # Throw away anything old, so that a new byte can come in.
    li $t0, 0x1003               # Select the pad in port 1.
    sh $t0, PAD_CTRL
    li $t4, 0x01
    jal exchange
    li $t4, 0x42
    jal exchange
    move $t6, $t4                # What kind of pad it is.
    li $t4, 0
    jal exchange
    li $t4, 0
    jal exchange
    not $v1, $t4
    andi $v1, 0xFF
    li $t4, 0
    jal exchange
    not $v0, $t4
    andi $v0, 0xFF
    li $t0, 0x73                 # A pad in analog mode.
    bne $t6, $t0, 2f
    la $t7, sticks
1:  li $t4, 0
    jal exchange
    sb $t4, 0($t7)
    addiu $t7, 1
    andi $t0, $t7, 3
    bnez $t0, 1b
2:  sh $zero, PAD_CTRL
    jr $t5

exchange:                        # Send t4 to the pad, and get its answer in t4.
    li $t0, 300                  # The pad needs time between bytes.
1:  addiu $t0, -1
    bnez $t0, 1b
    sb $t4, PAD_DATA
2:  lhu $t0, PAD_STATUS
    andi $t0, 2
    beqz $t0, 2b
    lbu $t4, PAD_DATA
    jr $ra

idle:
    andi $t0, $v1, START
    beqz $t0, 1f
    sw $zero, index
    la $t0, record
    sw $t0, state
    li $a0, 0x0000FF
    b set_colour
1:  jr $ra

record:
    andi $t0, $v1, SELECT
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
    sll $a0, $s0, 11
    jal set_colour
    addiu $s0, -1
    bnez $s0, 1b
    la $ra, loop
    b reset_game
