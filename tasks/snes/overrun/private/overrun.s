; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; The game runs on the SA-1, a second processor in the cartridge. The console's own
; processor only passes on the buttons and shows a color, as in some real games.
;
; Press SELECT to record. Every frame, eight of the held buttons are stored as one byte.
; Press START on its own to finish, which calls the "on done" routine.
; Bug: record never checks the index against COMBO_LEN, so a long recording
; overwrites on_done, which sits directly after the buffer.

.p816
.smart

COMBO_LEN = 32
KEY_START = $10
KEY_SELECT = $20

; The SA-1's internal RAM, which both processors can use.
joy = $3010
frame = $3011
color = $3012
index = $3013
state = $3014 ; 2 bytes
count = $3016
combo = $3100
on_done = combo + COMBO_LEN

.segment "CODE"

; The console's processor.
start:
    sei
    clc
    xce
    rep #$10
    sep #$20
    .a8
    .i16
    ldx #$1FFF
    txs
    lda #$8F
    sta $2100       ; Screen off.
    stz $4200
    stz $420B
    stz $420C
    stz $212C       ; No layers, only the backdrop color.
    stz $212D
    stz $2130
    stz $2131
    stz $2133
    stz $2105

    lda #$20
    sta $2200       ; Hold the SA-1 in reset.
    ldx #sa1_start
    stx $2203
    lda #$80
    sta $2226       ; Both may write cartridge RAM.
    stz $2228
    lda #$FF
    sta $2229       ; We may write internal RAM.
    stz joy
    stz frame
    lda #$21
    sta color
    stz $2200       ; Start it.

    lda #$0F
    sta $2100
    lda #$81
    sta $4200       ; NMI and automatic reading of the pads.
:   wai
    bra :-

nmi:
    rep #$30
    pha
    sep #$20
    .a8
    lda $4210
    stz $2121
    lda color
    sta $2122
    stz $2122
:   lda $4212       ; Until the console starts to read the pads,
    lsr a
    bcc :-
:   lda $4212       ; and until it has.
    lsr a
    bcs :-
    lda $4219       ; B, Y, Select, Start, up, down, left, right.
    sta joy
    lda #1
    sta frame
    rep #$20
    .a16
    pla
irq:
    rti

; The SA-1.
    .a8
    .i8
sa1_start:
    sei
    clc
    xce
    rep #$10
    .i16
    ldx #$37FF
    txs
    sep #$30
    .a8
    .i8
    lda #$FF
    sta $222A       ; The SA-1 may write internal RAM.
    lda #$80
    sta $2227       ; And cartridge RAM.
    jsr reset_game
@loop:
    jsr wait_frame
    jsr @call
    bra @loop
@call:
    jmp (state)

reset_game:
    ldx #<idle
    stx state
    ldx #>idle
    stx state + 1
    ldx #<celebrate
    stx on_done
    ldx #>celebrate
    stx on_done + 1
    lda #$21
    sta color
    rts

; Waits for the next frame and returns the held buttons in A. Keeps X and Y.
.export wait_frame
wait_frame:
    stz frame
:   lda frame
    beq :-
    lda joy
    rts

idle:
    lda joy
    and #KEY_SELECT
    beq @out
    stz index
    lda #<record
    sta state
    lda #>record
    sta state + 1
    lda #$1F
    sta color
@out:
    rts

record:
    lda joy
    cmp #KEY_START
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
    eor #$1F
    sta color
    dec count
    bne @flash
    jmp reset_game

.segment "HEADER"
    .byte "OVERRUN              " ; 21 characters.
    .byte $23       ; SA-1 memory map.
    .byte $34       ; ROM, RAM and SA-1.
    .byte $05       ; 32 KiB of ROM.
    .byte $05       ; 32 KiB of RAM.
    .byte $01       ; North America.
    .byte $00, $00
    .word $FFFF, $0000 ; Checksums.
    .word 0, 0, irq, irq, irq, nmi, 0, irq          ; Native mode.
    .word 0, 0, irq, 0, irq, irq, start, irq        ; Emulation mode.
