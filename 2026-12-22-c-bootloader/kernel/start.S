.intel_syntax noprefix
.code32
.section .text.start, "ax"
.globl _start
_start:
    mov esp, offset stack_top   # own stack: the loader's sits in memory a real kernel would reuse
    push ebx
    push eax
    call kmain
1:  cli
    hlt
    jmp 1b
.section .bss
.balign 16
    .skip 16384
stack_top:
.section .note.GNU-stack, "", @progbits
