# Boot code: from Multiboot's 32-bit protected mode to 64-bit long mode.
#
# QEMU (acting as a Multiboot loader) jumps to _start with:
#   EAX = 0x2BADB002, EBX = physical address of the Multiboot info,
#   paging off, interrupts off, flat 32-bit segments, no usable stack.
#
# To reach long mode we need page tables (long mode requires paging), the
# PAE bit, the LME bit in the EFER MSR, paging switched on, and a far jump
# into a 64-bit code segment. Then we can call Rust.

.set MB_MAGIC, 0x1BADB002
.set MB_FLAGS, 0x00000003        # bit 0: page-align modules, bit 1: give us a memory map

.section .multiboot_header, "a"
.balign 4
    .long MB_MAGIC
    .long MB_FLAGS
    .long -(MB_MAGIC + MB_FLAGS)  # the three fields must sum to zero

.section .boot.text, "ax"
.code32
.global _start
_start:
    cli
    movl $boot_stack_top, %esp
    movl %eax, %edi              # Multiboot magic -> 1st argument of kernel_main
    movl %ebx, %esi              # Multiboot info  -> 2nd argument

    # CPUID 0x80000001 EDX bit 29 says whether the CPU can do long mode.
    movl $0x80000000, %eax
    cpuid
    cmpl $0x80000001, %eax
    jb no_long_mode
    movl $0x80000001, %eax
    cpuid
    testl $(1 << 29), %edx
    jz no_long_mode

    # Identity-map the first 1 GiB with 512 2-MiB pages:
    #   P4[0] -> P3, P3[0] -> P2, P2[i] -> i * 2 MiB (PRESENT|WRITABLE|HUGE)
    movl $boot_p3, %eax
    orl $0x3, %eax
    movl %eax, boot_p4
    movl $boot_p2, %eax
    orl $0x3, %eax
    movl %eax, boot_p3
    xorl %ecx, %ecx
1:  movl %ecx, %eax
    shll $21, %eax
    orl $0x83, %eax
    movl %eax, boot_p2(,%ecx,8)
    incl %ecx
    cmpl $512, %ecx
    jne 1b

    movl $boot_p4, %eax
    movl %eax, %cr3

    movl %cr4, %eax
    orl $(1 << 5), %eax          # PAE
    movl %eax, %cr4

    movl $0xC0000080, %ecx       # EFER
    rdmsr
    orl $(1 << 8), %eax          # LME: long mode enable
    wrmsr

    movl %cr0, %eax
    orl $((1 << 31) | (1 << 16)), %eax  # PG: paging, WP: honour read-only pages in ring 0
    movl %eax, %cr0

    # Paging is on and we are in compatibility mode. Load a GDT with a
    # 64-bit code segment and far-jump into it.
    lgdt boot_gdt_pointer
    ljmp $0x08, $long_mode_start

no_long_mode:
    # Say why on the serial port, then ask QEMU's isa-debug-exit device to
    # quit (exit status (0x12 << 1) | 1 = 37). On real hardware the out to
    # port 0xf4 does nothing and we halt.
    movl $no_lm_msg, %esi
2:  movb (%esi), %al
    testb %al, %al
    jz 3f
    movw $0x3F8, %dx
    outb %al, %dx
    incl %esi
    jmp 2b
3:  movw $0xf4, %dx
    movl $0x12, %eax
    outl %eax, %dx
4:  hlt
    jmp 4b

.code64
long_mode_start:
    xorw %ax, %ax                # data segment registers are ignored in
    movw %ax, %ds                # long mode, but must not hold stale
    movw %ax, %es                # 32-bit selectors
    movw %ax, %fs
    movw %ax, %gs
    movw %ax, %ss
    # The upper halves of 64-bit registers are undefined after the switch;
    # writing the 32-bit halves zero-extends them.
    movl %edi, %edi
    movl %esi, %esi
    call kernel_main
5:  hlt
    jmp 5b

.section .rodata
.balign 8
boot_gdt:
    .quad 0                      # null descriptor
    .quad 0x00AF9A000000FFFF     # 0x08: 64-bit ring-0 code (L bit set)
boot_gdt_pointer:
    .word boot_gdt_pointer - boot_gdt - 1
    .long boot_gdt
no_lm_msg:
    .asciz "boot error: this CPU does not support 64-bit long mode\n"

.section .boot.bss, "aw", @nobits
.balign 4096
.global boot_p4
boot_p4:    .skip 4096
boot_p3:    .skip 4096
boot_p2:    .skip 4096
.balign 16
boot_stack: .skip 64 * 1024
boot_stack_top:
