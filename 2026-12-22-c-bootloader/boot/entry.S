# Stage 2, assembly half: enter 32-bit protected mode, start the C code, and let the C code call the BIOS.
.intel_syntax noprefix
.set CODE32, 0x08
.set DATA32, 0x10
.set CODE16, 0x18
.set DATA16, 0x20

.section .entry, "awx"
.code16
.globl _start
_start:
    jmp start16
    .org 4, 0
.globl header                   # struct stage2_header in loader/loader.c; filled in by tools/mkimage.c
header:
    .ascii "BLD2"
    .fill 80, 1, 0
.globl boot_drive
boot_drive: .long 0

start16:
    cli
    xor ax, ax
    mov ds, ax
    mov [boot_drive], dl
    lgdt [gdt_ptr]
    mov eax, cr0
    or al, 1
    mov cr0, eax
    jmp CODE32:start32          # the far jump loads CS, which is what really switches to 32-bit code

.code32
start32:
    mov ax, DATA32
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov fs, ax
    mov gs, ax
    mov esp, 0x7C00             # below 64 KiB, so the same stack also works in real mode
    cld
    mov edi, offset __bss_start # .bss isn't in the file, so nobody has cleared it yet
    mov ecx, offset __bss_end
    sub ecx, edi
    xor eax, eax
    rep stosb
    call loader_main
hang:
    cli
    hlt
    jmp hang

# void bios_int(uint8_t number, struct bios_regs *regs)
# Drops to real mode, runs one BIOS interrupt with these registers, and comes back with the results.
.globl bios_int
bios_int:
    push ebp
    push ebx
    push esi
    push edi
    mov eax, [esp + 20]
    mov [int_number], al
    mov esi, [esp + 24]
    mov edi, offset regs
    mov ecx, 9
    rep movsd
    mov [saved_esp], esp
    jmp CODE16:1f               # leave through a 16-bit segment, so CS has a 64 KiB limit and 16-bit defaults
.code16
1:  mov ax, DATA16
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov fs, ax
    mov gs, ax
    mov eax, cr0
    and al, 0xFE
    mov cr0, eax
    jmp 0:2f
2:  xor ax, ax
    mov ds, ax
    mov ss, ax
    mov fs, ax
    mov gs, ax
    lidt [real_idt]
    mov es, [r_es]
    mov eax, [r_eax]
    mov ebx, [r_ebx]
    mov ecx, [r_ecx]
    mov edx, [r_edx]
    mov esi, [r_esi]
    mov edi, [r_edi]
    mov ebp, [r_ebp]
    mov ds, [r_ds]
    sti
    .byte 0xCD                  # INT; the operand is patched above
int_number: .byte 0
    cli
    mov cs:[r_eax], eax         # DS now belongs to the BIOS call, but CS is still 0
    mov cs:[r_ebx], ebx
    mov cs:[r_ecx], ecx
    mov cs:[r_edx], edx
    mov cs:[r_esi], esi
    mov cs:[r_edi], edi
    mov cs:[r_ebp], ebp
    mov cs:[r_ds], ds
    mov cs:[r_es], es
    pushfd
    pop dword ptr cs:[r_flags]
    xor ax, ax
    mov ds, ax
    lgdt [gdt_ptr]              # the BIOS may have loaded a GDT of its own
    mov eax, cr0
    or al, 1
    mov cr0, eax
    jmp CODE32:3f
.code32
3:  mov ax, DATA32
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov fs, ax
    mov gs, ax
    mov esp, [saved_esp]
    cld
    mov esi, offset regs
    mov edi, [esp + 24]
    mov ecx, 9
    rep movsd
    pop edi
    pop esi
    pop ebx
    pop ebp
    ret

# void enter_kernel(uint32_t entry, uint32_t magic, const struct boot_info *info)
.globl enter_kernel
enter_kernel:
    mov ecx, [esp + 4]
    mov eax, [esp + 8]
    mov ebx, [esp + 12]
    jmp ecx

.balign 8
gdt:
    .quad 0
    .quad 0x00CF9A000000FFFF    # 0x08 code, 32-bit, base 0, 4 GiB
    .quad 0x00CF92000000FFFF    # 0x10 data, 32-bit, base 0, 4 GiB
    .quad 0x00009A000000FFFF    # 0x18 code, 16-bit, base 0, 64 KiB
    .quad 0x000092000000FFFF    # 0x20 data, 16-bit, base 0, 64 KiB
gdt_ptr:
    .word gdt_ptr - gdt - 1
    .long gdt
real_idt:
    .word 0x3FF
    .long 0
.balign 4
saved_esp: .long 0
regs:
r_eax: .long 0
r_ebx: .long 0
r_ecx: .long 0
r_edx: .long 0
r_esi: .long 0
r_edi: .long 0
r_ebp: .long 0
r_ds: .word 0
r_es: .word 0
r_flags: .long 0

.section .note.GNU-stack, "", @progbits
