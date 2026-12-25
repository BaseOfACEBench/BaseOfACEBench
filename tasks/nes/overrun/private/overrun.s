; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; Press START to record. Every frame, the held buttons are stored as one byte.
; Press SELECT on its own to finish, which calls the "on done" routine.
; Bug: record never checks the index against COMBO_LEN, so a long recording
; overwrites on_done, which sits directly after the buffer.

COMBO_LEN = 32
KEY_SELECT = $04
KEY_START = $08

joy = $10
frame = $11
index = $12
color = $13
state = $14 ; 2 bytes
count = $16
combo = $0300
on_done = combo + COMBO_LEN

.segment "HEADER"
    .byte "NES", $1A, 1, 0, 0, 0

.segment "CODE"
start:
    sei
    cld
    ldx #0
    stx $2000
    stx $2001
    stx $4010
    dex
    txs
:   bit $2002 ; Two frames until the PPU is ready.
    bpl :-
:   bit $2002
    bpl :-
    lda #0
    sta frame
    jsr reset_game
    lda #$80
    sta $2000
@loop:
    jsr wait_frame
    jsr @call
    jmp @loop
@call:
    jmp (state)

reset_game:
    lda #<idle
    sta state
    lda #>idle
    sta state + 1
    lda #<celebrate
    sta on_done
    lda #>celebrate
    sta on_done + 1
    lda #$21
    sta color
    rts

; Waits for the next frame and returns the held buttons in A. Keeps X and Y.
.export wait_frame
wait_frame:
    lda #0
    sta frame
:   lda frame
    beq :-
    lda joy
    rts

idle:
    lda joy
    and #KEY_START
    beq @out
    lda #0
    sta index
    lda #<record
    sta state
    lda #>record
    sta state + 1
    lda #$16
    sta color
@out:
    rts

record:
    lda joy
    cmp #KEY_SELECT
    beq @done
    ldx index
    sta combo,x
    inc index
    rts
@done:
    jmp (on_done)

celebrate:
    lda #30
    sta count
@flash:
    jsr wait_frame
    lda color
    eor #$0F
    sta color
    dec count
    bne @flash
    jmp reset_game

nmi:
    pha
    txa
    pha
    lda #$3F ; The background color.
    sta $2006
    lda #0
    sta $2006
    lda color
    sta $2007
    lda #0
    sta $2006
    sta $2006
    ldx #1
    stx $4016
    dex
    stx $4016
    ldx #8
:   lda $4016
    lsr a
    ror joy ; A ends up in bit 0, Right in bit 7.
    dex
    bne :-
    lda #1
    sta frame
    pla
    tax
    pla
irq:
    rti

.segment "VECTORS"
    .addr nmi, start, irq
