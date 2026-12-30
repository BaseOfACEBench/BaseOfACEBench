; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; Press START to record. Then every frame stores one byte: the first pad's 8 buttons. Press FINISH to end, which
; calls the "on done" routine. START and FINISH are buttons I and II of the second pad. Bug: record never checks
; the index against COMBO_LEN, so a long recording overwrites on_done, which sits directly after the buffer.
;
; With -DSGX=1, the buffer is in the part of RAM that only the SuperGrafx has. With -DCD=1, this is a program on CD,
; which the System Card loads to $4000.

.setcpu "HuC6280"

COMBO_LEN = 32
START     = $01
FINISH    = $02

VDC_STATUS = $0000              ; Also selects a register. These need a:, or they would be zero page addresses.
VDC_LOW    = $0002
VDC_HIGH   = $0003
VCE_CONTROL = $0400
VCE_ADDRESS = $0402
VCE_DATA    = $0404
JOYPAD      = $1000
IRQ_MASK    = $1402

.segment "ZEROPAGE"             ; At $2000.
joy:    .res 1                  ; I, II, Select, Run, up, right, down, left. 1 is pressed.
joy2:   .res 1
sums:   .res 3                  ; Of what the other pads ever were. Only a test of the emulator looks at these.
index:  .res 1
color:  .res 1
timer:  .res 1
half:   .res 1

.ifdef SGX
.segment "MORE"                 ; At $4000, the second of four parts.
.else
.segment "BSS"                  ; At $2200, after the stack.
.endif
combo:   .res COMBO_LEN
on_done: .res 2

.export wait_frame

.segment "CODE"
reset:
        sei
        csh
        cld
        lda #$FF                ; The hardware at $0000, and RAM at $2000 and $4000.
        tam #%00000001
        lda #$F8
        tam #%00000010
.ifndef CD
        lda #$F9
        tam #%00000100
.endif
        ldx #$FF
        txs
        lda #$07                ; No interrupts. The game asks the VDC when a frame is over.
        sta IRQ_MASK
        stz VCE_CONTROL
        ldx #0
vdc_next:
        lda vdc_setup,x
        bmi reset_game
        sta a:VDC_STATUS
        lda vdc_setup+1,x
        sta a:VDC_LOW
        lda vdc_setup+2,x
        sta a:VDC_HIGH
        inx
        inx
        inx
        bra vdc_next

reset_game:
        lda #<celebrate
        sta on_done
        lda #>celebrate
        sta on_done+1
        lda #$02                ; Blue
        sta color

idle:
        jsr wait_frame
        lda joy2
        and #START
        beq idle
        stz index
        lda #$38                ; Red
        sta color

record:
        jsr wait_frame
        lda joy2
        and #FINISH
        bne done
        ldx index
        lda joy
        sta combo,x
        inc index
        bra record
done:
        jmp (on_done)

celebrate:
        lda #30
        sta timer
flash:
        jsr wait_frame
        lda color
        eor #$3A
        sta color
        dec timer
        bne flash
        bra reset_game

; Waits for the next frame, and reads the five pads of the multitap. Changes A only.
wait_frame:
        lda a:VDC_STATUS
        and #$20
        beq wait_frame

        ; The whole screen has the first color of the backgrounds, or outside of it, of the sprites.
        stz VCE_ADDRESS
        stz VCE_ADDRESS+1
        lda color
        sta VCE_DATA
        stz VCE_DATA+1
        stz VCE_ADDRESS
        lda #1
        sta VCE_ADDRESS+1
        lda color
        sta VCE_DATA
        stz VCE_DATA+1

        lda #1                  ; Start with the first pad.
        sta JOYPAD
        lda #3
        sta JOYPAD
        jsr read_pad
        sta joy
        jsr read_pad
        sta joy2
        jsr read_pad
        adc sums
        sta sums
        jsr read_pad
        adc sums+1
        sta sums+1
        jsr read_pad
        adc sums+2
        sta sums+2
        rts

; Reads a pad, and goes on to the next.
read_pad:
        lda #1
        sta JOYPAD
        jsr settle
        lda JOYPAD
        asl a
        asl a
        asl a
        asl a
        sta half
        stz JOYPAD
        jsr settle
        lda JOYPAD
        and #$0F
        ora half
        eor #$FF
settle:
        rts

vdc_setup:
        .byte 5, $08, $00       ; No picture, and say when a frame is over.
        .byte 9, $00, $00
        .byte 10, $02, $02      ; The usual sizes: 256 x 224.
        .byte 11, $1F, $04
        .byte 12, $02, $0D
        .byte 13, $DF, $00
        .byte 14, $03, $00
        .byte $FF

.ifndef CD
nothing:
        rti

.segment "VECTORS"
        .word nothing, nothing, nothing, nothing, reset
.endif
