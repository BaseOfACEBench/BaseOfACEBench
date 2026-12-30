; A tiny open replacement for the System Card, the HuCard that starts games on CD. It has none of the routines
; that commercial games call. It finds the first data track, reads there what to load, and starts that, as the real
; one does: see "IPL information block" in build_disc.py.

.setcpu "HuC6280"

CD_STATUS  = $1800              ; Read: busy, request, message, command, input. Write: select the drive.
CD_DATA    = $1801
CD_CONTROL = $1802              ; Bit 7 acknowledges a byte.
CD_RESET   = $1804
IRQ_MASK   = $1402

.segment "ZEROPAGE"
command: .res 6
track:   .res 1                 ; Its number, in binary-coded decimal.
time:    .res 4                 ; Minute, second and frame where it starts, also in that, and its control field.
sector:  .res 3                 ; Low byte first
count:   .res 1
to:      .res 2
status:  .res 1

.segment "BSS"
block:   .res 2048              ; The IPL information block

.segment "CODE"
reset:
        sei
        csh
        cld
        lda #$FF                ; The hardware at $0000, and RAM at $2000.
        tam #%00000001
        lda #$F8
        tam #%00000010
        ldx #$FF
        txs
        lda #$07
        sta IRQ_MASK
        lda #$02
        sta CD_RESET
        stz CD_RESET
        stz CD_CONTROL

        ; Where does each track start? Take the first with data.
        stz track
next_track:
        sed
        lda track
        clc
        adc #1
        cld
        sta track
        stz command+3
        stz command+4
        stz command+5
        lda #$DE                ; Read the table of contents:
        sta command
        lda #2                  ; the start of a track.
        sta command+1
        lda track
        sta command+2
        lda #<time
        sta to
        lda #$20                ; The zero page is there.
        sta to+1
        ldx #10
        jsr transfer
        lda time+3
        and #4
        beq next_track

        ; Sector = (minute * 60 + second) * 75 + frame - 150, by counting down.
        lda #<($1000000 - 150)
        sta sector
        lda #>($1000000 - 150)
        sta sector+1
        lda #^($1000000 - 150)
        sta sector+2
        sed
minutes:
        lda time
        beq seconds
        sec
        sbc #1
        sta time
        ldx #60
minute:
        jsr add_second
        dex
        bne minute
        bra minutes
seconds:
        lda time+1
        beq frames
        sec
        sbc #1
        sta time+1
        jsr add_second
        bra seconds
frames:
        lda time+2
        beq found
        sec
        sbc #1
        sta time+2
        lda #1
        jsr add
        bra frames
found:
        cld

        ; The block is in the track's second sector. Other sectors count from its first.
        ldx #2
keep:
        lda sector,x
        pha
        dex
        bpl keep
        lda #1
        jsr add
        lda #1
        sta count
        lda #<block
        sta to
        lda #>block
        sta to+1
        jsr read
        pla
        clc
        adc block+2
        sta sector
        pla
        adc block+1
        sta sector+1
        pla
        adc block
        sta sector+2
        lda block+3
        sta count
        lda block+4
        sta to
        lda block+5
        sta to+1
        ; What goes at $4000 to $DFFF, as a distance from the CD's own RAM.
        lda block+8
        ora #$80
        tam #%00000100
        lda block+9
        ora #$80
        tam #%00001000
        lda block+10
        ora #$80
        tam #%00010000
        lda block+11
        ora #$80
        tam #%00100000
        lda block+12
        ora #$80
        tam #%01000000
        jsr read
        jmp (block+6)

add_second:                     ; 75 sectors
        lda #75
add:                            ; A sectors
        php
        cld
        clc
        adc sector
        sta sector
        bcc added
        inc sector+1
        bne added
        inc sector+2
added:
        plp
        rts

; Read `count` sectors to `to`, again and again until the drive has no complaint.
read:
        lda #$08
        sta command
        lda sector+2
        and #$1F
        sta command+1
        lda sector+1
        sta command+2
        lda sector
        sta command+3
        lda count
        sta command+4
        stz command+5
        ldx #6

; Give the drive a command of X bytes, and put what it sends at `to`.
transfer:
        lda to
        pha
        lda to+1
        pha
        stx status
        lda #$81                ; Select it.
        sta CD_DATA
        sta CD_STATUS
        clx
phase:
        lda CD_STATUS
        bpl done                ; It is no longer busy.
        and #$40
        beq phase
        lda CD_STATUS
        and #$38
        cmp #$10
        bne input
        cla
        cpx status              ; Only the first few bytes of the longer kind have a meaning.
        bcs send
        cpx #6
        bcs send
        lda command,x
send:
        inx
        sta CD_DATA
        jsr acknowledge
        bra phase
input:
        tay
        lda CD_DATA
        cpy #$08
        bne no_data
        sta (to)
        inc to
        bne taken
        inc to+1
        bra taken
no_data:
        cpy #$18                ; Not the message at the end.
        bne taken
        sta status
taken:
        jsr acknowledge
        bra phase
done:
        pla
        tay
        pla
        ldx status              ; 0 is good.
        beq good
        sta to
        sty to+1
        ldx #6
        lda command
        cmp #$DE
        bne transfer
        ldx #10
        bra transfer
good:
        rts

acknowledge:
        lda #$80
        sta CD_CONTROL
released:
        lda CD_STATUS
        and #$40
        bne released
        stz CD_CONTROL
        rts

nothing:
        rti

.segment "VECTORS"
        .word nothing, nothing, nothing, nothing, reset
