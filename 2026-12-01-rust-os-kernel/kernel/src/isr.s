# Interrupt entry stubs.
#
# The CPU pushes SS, RSP, RFLAGS, CS and RIP (and, for a few exceptions, an
# error code), then jumps to the handler address in the IDT. Each stub below
# makes the stack look the same for every vector: it pushes a dummy error
# code if the CPU didn't, then the vector number, and jumps to the common
# code, which saves the general-purpose registers and calls Rust with a
# pointer to all of it (an `InterruptFrame`).
#
# The CPU aligns RSP to 16 bytes before pushing its frame. 2 + 15 more
# 8-byte pushes keep it 16-byte aligned, as the C ABI wants at the call.

.section .text
.code64

.macro STUB n
isr_stub_\n:
    .if (\n == 8) || (\n == 10) || (\n == 11) || (\n == 12) || (\n == 13) || (\n == 14) || (\n == 17) || (\n == 21) || (\n == 29) || (\n == 30)
    .else
    pushq $0
    .endif
    pushq $\n
    jmp isr_common
.endm

.irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47
STUB \n
.endr

isr_common:
    pushq %rax
    pushq %rbx
    pushq %rcx
    pushq %rdx
    pushq %rsi
    pushq %rdi
    pushq %rbp
    pushq %r8
    pushq %r9
    pushq %r10
    pushq %r11
    pushq %r12
    pushq %r13
    pushq %r14
    pushq %r15
    cld                          # the ABI expects the direction flag clear
    movq %rsp, %rdi
    call interrupt_dispatch
    popq %r15
    popq %r14
    popq %r13
    popq %r12
    popq %r11
    popq %r10
    popq %r9
    popq %r8
    popq %rbp
    popq %rdi
    popq %rsi
    popq %rdx
    popq %rcx
    popq %rbx
    popq %rax
    addq $16, %rsp               # vector number and error code
    iretq

.section .rodata
.balign 8
.global isr_stub_table
isr_stub_table:
.irp n, 0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47
    .quad isr_stub_\n
.endr
