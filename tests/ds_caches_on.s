    @ Turns the caches on for main RAM, as the startup code of commercial games does.
    ldr r0, =0x0200002B
    mcr p15, 0, r0, c6, c1, 0
    mov r0, #2
    mcr p15, 0, r0, c2, c0, 0
    mcr p15, 0, r0, c2, c0, 1
    mcr p15, 0, r0, c3, c0, 0
    ldr r0, =0x33333333
    mcr p15, 0, r0, c5, c0, 2
    mcr p15, 0, r0, c5, c0, 3
    mov r0, #0
    mcr p15, 0, r0, c7, c5, 0
    mcr p15, 0, r0, c7, c6, 0
    mrc p15, 0, r0, c1, c0, 0
    ldr r1, =0x1005
    orr r0, r0, r1
    mcr p15, 0, r0, c1, c0, 0
