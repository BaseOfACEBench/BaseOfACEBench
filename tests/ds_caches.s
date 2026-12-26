@ Shows if an emulator lets the caches of the ARM9 differ from memory. Results go to 0x02300000,
@ which is not cached.
@ Each case leaves 1 (old code ran) or 2 (new code ran).
    .arm
    .section .header, "a"
    .ascii "CACHETEST\0\0\0"
    .ascii "ACTEXX"
    .org 0x20
    .word 0x1000, arm9, arm9, arm9_end - arm9
    .word 0x2000, arm7, arm7, arm7_end - arm7
    .org 0x80
    .word 0x4000, 0x4000
    .org 0x200
    .section .arm9, "ax"
arm9:
    ldr r0, =0x0200002B            @ region 1: main RAM, 4 MB
    mcr p15, 0, r0, c6, c1, 0
    ldr r0, =0x0230001F            @ region 3: 64 KB of results
    mcr p15, 0, r0, c6, c3, 0
    mov r0, #2                     @ only region 1 is cached
    mcr p15, 0, r0, c2, c0, 0
    mcr p15, 0, r0, c2, c0, 1
    mcr p15, 0, r0, c3, c0, 0      @ write-back
    ldr r0, =0x33333333
    mcr p15, 0, r0, c5, c0, 2
    mcr p15, 0, r0, c5, c0, 3
    mov r0, #0
    mcr p15, 0, r0, c7, c5, 0
    mcr p15, 0, r0, c7, c6, 0
    mrc p15, 0, r0, c1, c0, 0
    ldr r1, =0x1005                @ PU, data cache, instruction cache
    orr r0, r0, r1
    mcr p15, 0, r0, c1, c0, 0
    ldr r10, =0x02300000

    @ 0: fresh memory, never read or run. New code should run.
    ldr r4, =0x02210000
    bl write_new
    bl run
    @ 1: it ran before, then was overwritten. Old code should run (instruction cache).
    ldr r4, =0x02220000
    bl write_old
    bl call
    bl write_new
    bl run
    @ 2: as 1, with the instruction cache invalidated. New code should run.
    ldr r4, =0x02230000
    bl write_old
    bl call
    bl write_new
    mcr p15, 0, r4, c7, c5, 1
    bl run
    @ 3: it was read before, then overwritten. Old code should run (data cache holds the new).
    ldr r4, =0x02240000
    bl write_old
    ldr r0, [r4]
    bl write_new
    bl run
    @ 4: as 3, with the data cache cleaned. New code should run.
    ldr r4, =0x02250000
    bl write_old
    ldr r0, [r4]
    bl write_new
    mcr p15, 0, r4, c7, c10, 1
    mcr p15, 0, r0, c7, c10, 4
    bl run
    mov r0, #0xAA
    strb r0, [r10]
1:  b 1b

write_old:
    ldr r0, =0xE3A00001            @ mov r0, #1
    b 2f
write_new:
    ldr r0, =0xE3A00002            @ mov r0, #2
2:  ldr r1, =0xE12FFF1E            @ bx lr
    str r0, [r4]
    str r1, [r4, #4]
    bx lr
call:
    bx r4
run:
    mov r9, lr
    mov lr, pc
    bx r4
    strb r0, [r10], #1
    bx r9
    .ltorg
arm9_end:
    .section .arm7, "ax"
arm7: b arm7
arm7_end:
