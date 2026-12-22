OUTPUT_FORMAT(elf32-i386)
ENTRY(_start)
SECTIONS {
    . = 0x8000;
    .text : { *(.entry) *(.text*) }
    .rodata : { *(.rodata*) }
    .data : { *(.data*) }
    __bss_start = .;
    .bss : { *(.bss*) *(COMMON) }
    __bss_end = .;
    /DISCARD/ : { *(.comment) *(.note*) *(.eh_frame*) }
}
/* Real mode with DS = 0 can only reach the first 64 KiB, and disk reads land at 0x10000. */
ASSERT(__bss_end <= 0x10000, "stage 2 does not fit below 0x10000")
