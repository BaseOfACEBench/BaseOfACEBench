# Plays CD audio, and logs what the disc drive and the pad say. See tests/psx_discs.py.
# PAL is 1 for European consoles, and 0 for others.
#
# Every frame adds records of 16 bytes to `log`: the command, which interrupt answered it (0: none),
# how many bytes, and up to 13 bytes. Command 0xFF is the pad, and 0xFE an answer that came by itself.

    .equ log, 0x80040000
    .equ log_end, 0x80140000
    .equ next, 0x80020000        # Where the next record goes.
    .equ opened, 0x80020004      # Frames since the tray was closed, plus 1.

    .equ PAD_DATA, 0x1F801040
    .equ PAD_STATUS, 0x1F801044
    .equ PAD_MODE, 0x1F801048
    .equ PAD_CTRL, 0x1F80104A
    .equ PAD_BAUD, 0x1F80104E
    .equ IRQ_STATUS, 0x1F801070
    .equ IRQ_MASK, 0x1F801074
    .equ CD_INDEX, 0x1F801800
    .equ CD_COMMAND, 0x1F801801
    .equ CD_ARGUMENT, 0x1F801802
    .equ CD_FLAGS, 0x1F801803
    .equ GPU_CTRL, 0x1F801814
    .equ SPU, 0x1F801C00

    .text
    .set noat
    .set at=$k0
    .global _start
_start:
    sw $zero, IRQ_MASK
    li $t0, 0x40
    sh $t0, PAD_CTRL
    li $t0, 0x88
    sh $t0, PAD_BAUD
    li $t0, 0x0D
    sh $t0, PAD_MODE
    la $t0, screen               # 320x240, or 320x256 on a European console.
    la $t1, screen_end
1:  lw $t2, 0($t0)
    addiu $t0, 4
    sw $t2, GPU_CTRL
    bne $t0, $t1, 1b
    la $s7, SPU                  # Let CD audio through.
    li $t0, 0x3FFF
    sh $t0, 0x180($s7)
    sh $t0, 0x182($s7)
    li $t0, 0x7FFF
    sh $t0, 0x1B0($s7)
    sh $t0, 0x1B2($s7)
    li $t0, 0xC001
    sh $t0, 0x1AA($s7)
    la $t0, log
    sw $t0, next
    sw $zero, opened
    li $t0, 1                    # Allow all of the drive's interrupts.
    sb $t0, CD_INDEX
    li $t0, 0x1F
    sb $t0, CD_ARGUMENT
    sb $t0, CD_FLAGS
    jal begin

frame:
    li $t0, ~1                   # Wait for the next vertical blank.
    sw $t0, IRQ_STATUS
1:  lw $t0, IRQ_STATUS
    andi $t0, 1
    beqz $t0, 1b
    jal pad
    li $a0, 0x01                 # Getstat.
    jal ask
    move $s0, $v0
    li $a0, 0x11                 # GetlocP: channel Q of the subcode.
    jal ask
    andi $t0, $s0, 0x10          # Whether the tray is or was open.
    beqz $t0, 1f
    li $t0, 1
    sw $t0, opened
    b frame
1:  lw $t0, opened
    beqz $t0, frame
    addiu $t0, 1
    sw $t0, opened
    li $t1, 120                  # The new disc needs time.
    bne $t0, $t1, frame
    sw $zero, opened
    li $a0, 0x1E                 # ReadTOC.
    jal ask
    li $s1, 90
2:  li $t0, ~1
    sw $t0, IRQ_STATUS
3:  lw $t0, IRQ_STATUS
    andi $t0, 1
    beqz $t0, 3b
    addiu $s1, -1
    bnez $s1, 2b
    jal begin
    b frame

screen:
    .word 0x00000000, 0x05000000, 0x06C60260, 0x07040010, 0x08000001 | PAL << 3, 0x03000000
screen_end:

begin:                           # Ask for the table of contents, then play track 2.
    move $s6, $ra
    li $a1, 0x01                 # Setmode: CD audio.
    li $a0, 0x0E
    jal tell
    li $a0, 0x0C                 # Demute.
    jal ask
    li $a0, 0x13                 # GetTN: the track numbers.
    jal ask
    li $s1, 0
1:  move $a1, $s1
    li $a0, 0x14                 # GetTD: where a track starts.
    jal tell
    addiu $s1, 1
    li $t0, 5
    bne $s1, $t0, 1b
    li $a1, 2
    li $a0, 0x03                 # Play.
    jal tell
    jr $s6

ask:                             # Run command a0. Returns the first byte of the answer.
    li $a1, -1
tell:                            # The same, with argument a1.
    move $s5, $ra
    li $t0, 1
    sb $t0, CD_INDEX
    lbu $t1, CD_FLAGS
    andi $t1, 7
    beqz $t1, 1f
    move $s4, $a0                # Something else came first.
    li $a0, 0xFE
    jal store
    move $a0, $s4
1:  sb $zero, CD_INDEX
    bltz $a1, 2f
    sb $a1, CD_ARGUMENT
2:  sb $a0, CD_COMMAND
    li $t0, 1
    sb $t0, CD_INDEX
    li $t2, 40000
3:  lbu $t1, CD_FLAGS
    andi $t1, 7
    bnez $t1, 4f
    addiu $t2, -1
    bnez $t2, 3b
4:  jal store
    jr $s5

store:                           # Log a0 and the answer of kind t1, and accept it.
    lw $t3, next
    move $t4, $t3
    sb $a0, 0($t3)
    sb $t1, 1($t3)
    li $t5, 0
    li $v0, 0
1:  lbu $t0, CD_INDEX
    andi $t0, 0x20
    beqz $t0, 2f
    lbu $t0, CD_COMMAND
    bnez $t5, 3f
    move $v0, $t0
3:  sb $t0, 3($t4)
    addiu $t4, 1
    addiu $t5, 1
    li $t0, 13
    bne $t5, $t0, 1b
2:  sb $t5, 2($t3)
    li $t0, 0x1F
    sb $t0, CD_FLAGS
advance:                         # Go to the next record, while there is room.
    addiu $t3, 16
    la $t0, log_end
    beq $t3, $t0, 1f
    sw $t3, next
1:  jr $ra

pad:                             # Log the pad's answer.
    move $s5, $ra
    lw $t3, next
    li $t0, 0xFF
    sb $t0, 0($t3)
    move $t6, $t3
    li $t7, 9
    lbu $t0, PAD_DATA
    li $t0, 0x1003
    sh $t0, PAD_CTRL
    li $t4, 0x01
    jal exchange
    li $t4, 0x42
1:  jal exchange
    sb $t4, 3($t6)
    addiu $t6, 1
    li $t4, 0
    addiu $t7, -1
    bnez $t7, 1b
    sh $zero, PAD_CTRL
    jal advance
    jr $s5

exchange:                        # Send t4 to the pad, and get its answer in t4. A digital pad stops early.
    li $t0, 300
1:  addiu $t0, -1
    bnez $t0, 1b
    sb $t4, PAD_DATA
    li $t1, 1000
2:  lhu $t0, PAD_STATUS
    andi $t0, 2
    bnez $t0, 3f
    addiu $t1, -1
    bnez $t1, 2b
3:  lbu $t4, PAD_DATA
    jr $ra
