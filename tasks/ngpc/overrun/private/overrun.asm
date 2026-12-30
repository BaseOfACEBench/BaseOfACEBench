; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; Press Option to record. Then every two frames store one byte: the directions of the first frame, and then of the
; second. Press Option again to end, which calls the "on done" routine. Bug: record never checks the index against
; COMBO_LEN, so a long recording overwrites on_done, which sits directly after the buffer.

        cpu     96c141
        maxmode on
        supmode on

COMBO_LEN = 32

JOYPAD  = 6F82h                 ; Up, down, left, right, A, B, Option. The BIOS puts it here.
VBLANK  = 6FCCh                 ; Where the BIOS looks for our routine for the end of a picture.

; Work RAM.
joy     = 4000h
frames  = 4001h
timer   = 4002h
color   = 4004h                 ; 2 bytes: blue, green and red, 4 bits each.
combo   = 4100h
on_done = combo + COMBO_LEN     ; 4 bytes

        org     200000h
        db      "COPYRIGHT BY SNK CORPORATION"
        dd      reset
        dw      0ACEh           ; The game's number
        db      0, 10h          ; Version, and 10h for a game in color
        db      "OVERRUN     "
        db      16 dup (0)

reset:
        ei      7
        ld      xsp, 6C00h
        ld      xix, on_frame
        ld      (VBLANK), xix
        ldb     (8000h), 0C0h   ; Interrupt at the end of the picture.
        ldb     (8002h), 0      ; Show all of it.
        ldb     (8003h), 0
        ldb     (8004h), 160
        ldb     (8005h), 152
        ldb     (8118h), 80h    ; With one color, the first of the background's.
        ei      0

reset_game:
        ld      xix, celebrate
        ld      (on_done), xix
        ldw     (color), 0F00h  ; Blue
idle:
        call    wait_frame
        bit     6, a
        jr      z, idle
        ldw     (color), 000Fh  ; Red
        ld      xiz, combo
record:
        call    read_byte
        jr      c, done
        ld      (xiz+), a
        jr      record
done:
        ld      xix, (on_done)
        jp      (xix)

celebrate:
        ldb     (timer), 30
flash:
        call    wait_frame
        xorw    (color), 0F0Fh
        decb    1, (timer)
        jr      nz, flash
        jr      reset_game

; Two frames of directions as one byte in A. The carry is set if Option was held in the first. Changes W too.
read_byte:
        call    wait_frame
        bit     6, a
        jr      nz, option
        sll     4, a
        ld      w, a
        push    w
        call    wait_frame
        pop     w
        and     a, 0Fh
        or      a, w            ; Clears the carry.
        ret
option:
        scf
        ret

; Waits for the next frame, and reads the buttons into A. Changes W too.
wait_frame:
        ld      a, (frames)
wait:
        cp      a, (frames)
        jr      z, wait
        ldb     (6Fh), 4Eh      ; Tell the watchdog that the game is alive.
        ld      wa, (color)
        ld      (83E0h), wa
        ld      a, (JOYPAD)
        ld      (joy), a
        ret

on_frame:
        incb    1, (frames)
        reti

        org     20FFFFh         ; 64 KiB
        db      0FFh
