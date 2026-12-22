# Test boot sector: starts the real one the way an unfriendly BIOS might, at 07C0:0000 with junk in the
# registers and in memory. The test puts the real boot sector at cylinder 0, head 1, sector 18.
.intel_syntax noprefix
.code16
.globl _start
_start:
    cli
    xor ax, ax
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov sp, 0x600
    cld
    mov si, 0x7C00
    mov di, 0x600
    mov cx, 256
    rep movsw
    jmp 0:moved
moved:
    mov ax, 0x0201
    mov bx, 0x7C00
    mov cx, 18
    mov dh, 1
    int 0x13                    # DL is still the boot drive
    mov ax, 0x800               # QEMU's memory starts as zeroes; fill 0x8000..0xFFFF, where stage 2 will go
    mov es, ax
    xor di, di
    mov cx, 0x8000
    mov al, 0xCC
    rep stosb
    mov ax, 0x1234
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov bx, ax
    mov si, ax
    mov dh, 0xEE
    std
    jmp 0x07C0:0
    .org 510, 0
    .word 0xAA55
