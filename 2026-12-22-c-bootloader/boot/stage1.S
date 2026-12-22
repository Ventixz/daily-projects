# Stage 1: the 512-byte boot sector. The BIOS loads it at 0x7C00 in 16-bit real mode and jumps to it.
# Its only job is to load stage 2 from the sectors right after it, check it, and jump there.
.intel_syntax noprefix
.code16
.set STAGE2, 0x8000

.globl _start
_start:
    jmp short main
    nop
    # Some BIOSes treat a USB stick as a floppy and write drive parameters into bytes 3..89 of the boot
    # sector they have just loaded, where a FAT disk keeps its parameter block. Keep code out of there.
    .org 90, 0

main:
    cli
    xor ax, ax
    mov ds, ax
    mov es, ax
    mov ss, ax
    mov sp, 0x7C00              # the stack grows down from below this sector
    jmp 0:flush                 # some BIOSes start us at 07C0:0000; force CS = 0
flush:
    sti
    cld
    mov [drive], dl             # the BIOS passes the boot drive in DL

    # Are the LBA disk calls available? They exist for hard disks, but not for floppies.
    mov ah, 0x41
    mov bx, 0x55AA
    int 0x13
    jc use_chs
    cmp bx, 0xAA55
    jne use_chs
    test cl, 1
    jz use_chs
    inc byte ptr [lba_ok]
    jmp next_sector

use_chs:                        # ask for the geometry, to turn sector numbers into cylinder/head/sector
    mov ah, 0x08
    mov dl, [drive]
    xor di, di
    mov es, di
    int 0x13
    jc disk_error
    and cx, 0x3F                # low 6 bits of CL: sectors per track
    jz disk_error
    mov [spt], cx
    mov dl, dh                  # DH: highest head number
    xor dh, dh
    inc dx
    mov [heads], dx

next_sector:
    mov byte ptr [tries], 4
try:
    cmp byte ptr [lba_ok], 0
    je chs
    mov word ptr [dap_count], 1 # a failed call overwrites this with the number of sectors it did read
    mov si, offset dap
    mov ah, 0x42
    jmp call_bios
chs:
    mov ax, [dap_lba]
    xor dx, dx
    div word ptr [spt]
    inc dx                      # sectors count from 1, everything else from 0
    mov cx, dx
    xor dx, dx
    div word ptr [heads]        # AX = cylinder, DX = head
    mov dh, dl
    mov ch, al
    shl ah, 6
    or cl, ah                   # cylinder bits 8-9 live in the top of CL
    les bx, [dap_buf]
    mov ax, 0x0201
call_bios:
    mov dl, [drive]
    int 0x13
    jnc sector_ok
    xor ah, ah                  # reset the drive, then try again: floppies often need the motor to spin up
    mov dl, [drive]
    int 0x13
    dec byte ptr [tries]
    jnz try
disk_error:
    mov si, offset msg_disk
    jmp fail
sector_ok:
    inc word ptr [dap_lba]
    add word ptr [dap_buf + 2], 0x20   # 512 bytes further on, as a segment
    dec word ptr [remaining]
    jnz next_sector

    # mkimage chose a word in stage 2 so that all its 16-bit words add up to 0.
    # All zeroes also add up to 0, so check the magic number too.
    cmp dword ptr [STAGE2 + 4], 0x32444C42    # "BLD2"
    jne bad_stage2
    mov cx, [stage2_sectors]
    shl cx, 8                   # words
    mov si, STAGE2
    xor bx, bx
sum:
    lodsw
    add bx, ax
    loop sum
    test bx, bx
    jnz bad_stage2
    mov dl, [drive]
    jmp 0:STAGE2

bad_stage2:
    mov si, offset msg_bad
fail:
    lodsb
    test al, al
    jz hang
    mov ah, 0x0E
    mov bx, 7
    int 0x10
    jmp fail
hang:
    hlt
    jmp hang

msg_disk: .asciz "stage1: disk read error"
msg_bad:  .asciz "stage1: stage 2 is damaged"

drive:   .byte 0
lba_ok:  .byte 0
tries:   .byte 0
.balign 2
spt:     .word 0
heads:   .word 0
.balign 4
dap:                            # disk address packet for int 13h, AH=42h
    .byte 16, 0
dap_count: .word 1
dap_buf: .word 0, STAGE2 >> 4   # offset, segment
dap_lba: .long 1, 0

    .org 436, 0                 # assembly fails here if the code above grows too long
remaining:      .word 0         # both filled in by mkimage
stage2_sectors: .word 0
    .org 440, 0                 # 440..445 disk signature, 446..509 partition table: written by mkimage
    .org 510, 0
    .word 0xAA55
