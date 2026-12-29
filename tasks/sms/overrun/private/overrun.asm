; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; Press START to record. Then every step stores one byte. Press FINISH to end, which calls the "on done"
; routine. Bug: record never checks the index against COMBO_LEN, so a long recording overwrites on_done,
; which sits directly after the buffer.
;
; On the Master System, a step is one frame, and its byte is port $DC: the first pad, and up and down of the
; second. Button 1 of the second pad is START, and 2 is FINISH. With -DGG, this is a game for the Game Gear,
; which has too few buttons for that. There a step is two frames, with 4 bits each in the directions, and
; buttons 1 and 2 are START and FINISH.

COMBO_LEN       equ 32
    ifdef GG
START           equ $10
FINISH          equ $20
IDLE_COLOR      equ $60
    else
START           equ $04
FINISH          equ $08
IDLE_COLOR      equ $20
    endif

joy             equ $C010       ; Ports $DC and $DD, where 1 is pressed.
frame           equ $C012
index           equ $C013
color           equ $C014
combo           equ $C100
on_done         equ combo + COMBO_LEN

        org $0000
        di
        im 1
        ld sp, $DFF0
        jp start

        block $0038 - $, $FF    ; Padding. The rest runs once per frame.
        jp vblank

        block $0066 - $, $FF    ; The Master System's Pause button. Nothing happens.
        retn

        block $0080 - $, $FF
start:
        ld hl, vdp_setup
        ld bc, (vdp_setup_end - vdp_setup) * 256 + $BF
        otir
        xor a
        ld (frame), a
        in a, ($BF)
        ei

reset_game:
        ld hl, celebrate
        ld (on_done), hl
        ld a, IDLE_COLOR
        ld (color), a

idle:
        call wait_frame
    ifdef GG
        ld a, (joy)
    else
        ld a, (joy + 1)
    endif
        and START
        jr z, idle
        xor a
        ld (index), a
        ld a, $03               ; Red
        ld (color), a

record:
        call wait_input
        ld b, a
        ld a, c
        and FINISH
        jr nz, done
        ld a, (index)
        ld e, a
        ld d, 0
        ld hl, combo
        add hl, de
        ld (hl), b
        inc a
        ld (index), a
        jr record
done:
        ld hl, (on_done)
        jp (hl)

celebrate:
        ld b, 30
flash:
        call wait_frame
        ld a, (color)
        xor $33
        ld (color), a
        djnz flash
        jr reset_game

; Waits for the next frame. Changes A only.
wait_frame:
        xor a
        ld (frame), a
waiting:
        halt
        ld a, (frame)
        or a
        jr z, waiting
        ret

; Waits for the next step. Returns its byte in A, and in C what START and FINISH are in. Keeps the rest.
wait_input:
        call wait_frame
    ifdef GG
        ld a, (joy)
        and $0F
        ld c, a
        call wait_frame
        ld a, (joy)
        rlca
        rlca
        rlca
        rlca
        and $F0
        or c
        push af
        ld a, (joy)
        ld c, a
        pop af
    else
        ld a, (joy + 1)
        ld c, a
        ld a, (joy)
    endif
        ret

vblank:
        push af
        in a, ($BF)             ; This ends the interrupt.
        in a, ($DC)
        cpl
        ld (joy), a
        in a, ($DD)
        cpl
        ld (joy + 1), a
        ; The whole screen has the first color of the second palette.
    ifdef GG
        ld a, 32
    else
        ld a, 16
    endif
        out ($BF), a
        ld a, $C0
        out ($BF), a
        ld a, (color)
        out ($BE), a
    ifdef GG
        ld a, $04               ; Colors have 2 bytes here.
        out ($BE), a
    endif
        ld a, 1
        ld (frame), a
        pop af
        ei
        reti

vdp_setup:
        db $06, $80, $A0, $81, $F0, $87 ; Mode 4, interrupts but no picture, and the background color.
vdp_setup_end:

        block $7FF0 - $, $FF
        db "TMR SEGA", 0, 0, 0, 0, 0, 0, 0
    ifdef GG
        db $7C                  ; Game Gear, 32 KiB
    else
        db $4C                  ; Master System, 32 KiB
    endif
