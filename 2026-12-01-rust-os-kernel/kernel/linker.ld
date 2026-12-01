/* The kernel is loaded at 1 MiB, the traditional spot just above the BIOS
   area and VGA memory. The Multiboot header has to be in the first 8 KiB of
   the file, so it goes first. */
ENTRY(_start)

SECTIONS {
    . = 1M;
    __kernel_start = .;

    .multiboot : { KEEP(*(.multiboot_header)) }

    .text : ALIGN(4K) {
        *(.boot.text)
        *(.text .text.*)
    }

    .rodata : ALIGN(4K) {
        *(.rodata .rodata.*)
    }

    .data : ALIGN(4K) {
        *(.data .data.*)
        *(.got .got.*)
    }

    .bss : ALIGN(4K) {
        *(.boot.bss)
        *(.bss .bss.*)
        *(COMMON)
    }

    . = ALIGN(4K);
    __kernel_end = .;

    /DISCARD/ : { *(.eh_frame*) *(.comment) *(.note*) }
}
