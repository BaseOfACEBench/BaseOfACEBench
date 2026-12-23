; Overrun: a tiny homebrew "input recorder" with one planted bug.
;
; Press START to record. Every frame, the held buttons are stored as one byte.
; Press SELECT on its own to finish, which calls the "on done" routine.
; Bug: Record never checks the index against COMBO_LEN, so a long recording
; overwrites wOnDone, which sits directly after the buffer.

DEF COMBO_LEN EQU 32
DEF KEY_SELECT EQU $40
DEF KEY_START_BIT EQU 7

SECTION "VBlank", ROM0[$40]
    jp VBlank

SECTION "Header", ROM0[$100]
    nop
    jp Start
    ds $150 - @, 0

SECTION "Main", ROM0[$150]
Start:
    di
    ld sp, $DFFF
    xor a
    ldh [hJoy], a
    ldh [hFrame], a
    ldh [$FF0F], a
    ld a, 1
    ldh [$FFFF], a
    call ResetGame
    ei
.loop
    call WaitFrame
    ld hl, wState
    ld a, [hl+]
    ld h, [hl]
    ld l, a
    call CallHL
    jr .loop

CallHL:
    jp hl

ResetGame:
    ld a, LOW(Idle)
    ld [wState], a
    ld a, HIGH(Idle)
    ld [wState + 1], a
    ld a, LOW(Celebrate)
    ld [wOnDone], a
    ld a, HIGH(Celebrate)
    ld [wOnDone + 1], a
    ld a, $E4
    ldh [$FF47], a
    ret

; Waits for the next VBlank and returns the held buttons in A.
WaitFrame::
    xor a
    ldh [hFrame], a
.wait
    halt
    nop
    ldh a, [hFrame]
    and a
    jr z, .wait
    ldh a, [hJoy]
    ret

Idle:
    ldh a, [hJoy]
    bit KEY_START_BIT, a
    ret z
    xor a
    ld [wIndex], a
    ld a, LOW(Record)
    ld [wState], a
    ld a, HIGH(Record)
    ld [wState + 1], a
    ld a, $1B
    ldh [$FF47], a
    ret

Record:
    ldh a, [hJoy]
    cp KEY_SELECT
    jr z, .done
    ld b, a
    ld a, [wIndex]
    ld e, a
    inc a
    ld [wIndex], a
    ld d, 0
    ld hl, wCombo
    add hl, de
    ld [hl], b
    ret
.done
    ld hl, wOnDone
    ld a, [hl+]
    ld h, [hl]
    ld l, a
    jp hl

Celebrate:
    ld b, 30
.flash
    push bc
    call WaitFrame
    ldh a, [$FF47]
    cpl
    ldh [$FF47], a
    pop bc
    dec b
    jr nz, .flash
    jp ResetGame

VBlank:
    push af
    push bc
    ld a, $20
    ldh [$FF00], a
    ldh a, [$FF00]
    ldh a, [$FF00]
    cpl
    and $0F
    ld b, a
    ld a, $10
    ldh [$FF00], a
    ldh a, [$FF00]
    ldh a, [$FF00]
    ldh a, [$FF00]
    ldh a, [$FF00]
    cpl
    and $0F
    swap a
    or b
    ldh [hJoy], a
    ld a, $30
    ldh [$FF00], a
    ld a, 1
    ldh [hFrame], a
    pop bc
    pop af
    reti

SECTION "Vars", WRAM0[$C0F0]
wState:: ds 2
wIndex:: ds 1

SECTION "Combo", WRAM0[$C100]
wCombo:: ds COMBO_LEN
wOnDone:: ds 2

SECTION "High", HRAM[$FF80]
hJoy:: ds 1
hFrame:: ds 1
