; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; Press START to record. Every frame, the held X and Y buttons are stored as one byte.
; Press A to finish, which calls the "on done" routine.
; Bug: record never checks the index against COMBO_LEN, so a long recording
; overwrites on_done, which sits directly after the buffer.
;
; With -dCOLOR, this is a game for the Color that is played with the console upright.

cpu 186
bits 16

COMBO_LEN equ 32
KEY_START equ 1         ; In joy + 1.
KEY_A equ 2

joy equ 0x1000          ; X buttons in bits 0-3 and Y in 4-7, then the others.
frame equ 0x1002
index equ 0x1003
color equ 0x1004
state equ 0x1006
combo equ 0x1100
on_done equ combo + COMBO_LEN ; An offset and a segment, as code in RAM has another segment than here.

; The last 64 KiB of the cartridge are at F000:0000.
org 0
start:
    cli
    cld
    xor ax, ax
    mov ds, ax
    mov ss, ax
    mov sp, 0x2000
    out 0x00, ax        ; No layers: only the background color.
    out 0x14, al
    mov byte [frame], 0
%ifdef COLOR
    mov al, 0x80        ; Colors instead of greys.
    out 0x60, al
    mov word [0xFE00 + 2 * 2], 0x16C ; Blue, for the shade numbers below: 4 bits each of red, green and blue.
    mov word [0xFE00 + 2 * 5], 0xE43 ; Red
%endif
    call reset_game
    mov word [0x0E * 4], vblank ; Interrupt 6 of 8, from base 8.
    mov word [0x0E * 4 + 2], cs
    mov al, 8
    out 0xB0, al
    mov al, 0x40        ; Only when a frame ends.
    out 0xB2, al
    mov al, 0xFF
    out 0xB6, al
    mov al, 1
    out 0x14, al        ; Screen on.
    sti
.loop:
    call wait_frame
    call [state]
    jmp .loop

reset_game:
    mov word [state], idle
    mov word [on_done], celebrate
    mov word [on_done + 2], cs
    mov byte [color], 2
    ret

; Waits for the next frame and returns the held X and Y buttons in AL, and the others in AH.
; Keeps the other registers. Needs DS = 0.
wait_frame:
    mov byte [frame], 0
.wait:
    hlt
    cmp byte [frame], 0
    je .wait
    mov ax, [joy]
    ret

idle:
    test ah, KEY_START
    jz .out
    mov byte [index], 0
    mov word [state], record
    mov byte [color], 5
.out:
    ret

record:
    test ah, KEY_A
    jnz .done
    mov bl, [index]
    mov bh, 0
    mov [combo + bx], al
    inc byte [index]
    ret
.done:
    jmp far [on_done]

celebrate:
    mov cx, 30
.flash:
    call wait_frame
    xor byte [color], 7
    loop .flash
    jmp reset_game

vblank:
    push ax
    push cx
    mov al, 0x20        ; X buttons
    out 0xB5, al
    in al, 0xB5
    and al, 0x0F
    mov cl, al
    mov al, 0x10        ; Y buttons
    out 0xB5, al
    in al, 0xB5
    shl al, 4
    or cl, al
    mov al, 0x40        ; Start, A and B, in bits 1-3
    out 0xB5, al
    in al, 0xB5
    shr al, 1
    and al, 7
    mov ch, al
    push ds
    push 0
    pop ds
    mov [joy], cx
    mov byte [frame], 1
    mov al, [color]     ; A shade of the first WonderSwan, or a color of palette 0.
    out 0x01, al
    pop ds
    mov al, 0x40
    out 0xB6, al
    pop cx
    pop ax
    iret

times 0xFFF0 - ($ - $$) db 0xFF
    jmp 0xF000:start    ; Where the CPU starts.
    db 0, 0             ; No maintenance, no publisher
%ifdef COLOR
    db 1
%else
    db 0
%endif
    db 0, 0, 0, 0       ; Number, version, smallest ROM, no save data
%ifdef COLOR
    db 5                ; Upright, 16-bit bus
%else
    db 4
%endif
    db 0
    dw 0                ; The checksum, which nothing here reads.
