/* Where the parts are in the console's memory, and AT(...) in the file. */
SECTIONS
{
    .header 0          : AT(0x0000) { *(.header) }
    .arm9   0x02000000 : AT(0x1000) { *(.arm9) }
    .arm7   0x02380000 : AT(0x2000) { *(.arm7) }
    /DISCARD/ : { *(.ARM.attributes) }
}
