//! The Global Descriptor Table and the Task State Segment.
//!
//! Segmentation is mostly switched off in long mode, but two things still
//! need a GDT: the code segment selector (ring 0, 64-bit) and the TSS.
//!
//! The TSS no longer holds task state. What we need from it is the
//! Interrupt Stack Table: up to seven known-good stacks the CPU can switch to
//! when an interrupt arrives. A kernel stack overflow faults on the guard
//! page *below* the stack; the CPU then tries to push the page fault's frame
//! onto that same broken stack, fails, and raises a double fault. Unless the
//! double fault handler runs on a separate stack, that fails too, and the CPU
//! resets (a triple fault). So the double fault IDT entry uses IST slot 0.

use core::arch::asm;
use core::mem::size_of;

pub const KERNEL_CODE: u16 = 0x08;
pub const KERNEL_DATA: u16 = 0x10;
pub const TSS_SELECTOR: u16 = 0x18;
pub const DOUBLE_FAULT_IST_INDEX: usize = 0;

#[repr(C, packed(4))]
struct TaskStateSegment {
    _reserved1: u32,
    privilege_stacks: [u64; 3],
    _reserved2: u64,
    interrupt_stacks: [u64; 7],
    _reserved3: u64,
    _reserved4: u16,
    iomap_base: u16,
}

const DOUBLE_FAULT_STACK_SIZE: usize = 5 * 4096;

#[repr(C, align(16))]
struct Stack([u8; DOUBLE_FAULT_STACK_SIZE]);

static mut DOUBLE_FAULT_STACK: Stack = Stack([0; DOUBLE_FAULT_STACK_SIZE]);

static mut TSS: TaskStateSegment = TaskStateSegment {
    _reserved1: 0,
    privilege_stacks: [0; 3],
    _reserved2: 0,
    interrupt_stacks: [0; 7],
    _reserved3: 0,
    _reserved4: 0,
    iomap_base: size_of::<TaskStateSegment>() as u16, // no I/O permission bitmap
};

/// null, code, data, and the TSS descriptor, which is 16 bytes (two slots)
/// because it holds a 64-bit base address.
static mut GDT: [u64; 5] = [0, 0x00AF_9A00_0000_FFFF, 0x00CF_9200_0000_FFFF, 0, 0];

#[repr(C, packed(2))]
struct DescriptorTablePointer {
    limit: u16,
    base: u64,
}

fn tss_descriptor(base: u64, limit: u64) -> (u64, u64) {
    let mut low = limit & 0xffff;
    low |= (base & 0xff_ffff) << 16;
    low |= 0x89 << 40; // present, DPL 0, type 9 = available 64-bit TSS
    low |= ((limit >> 16) & 0xf) << 48;
    low |= ((base >> 24) & 0xff) << 56;
    (low, base >> 32)
}

pub fn init() {
    unsafe {
        let stack_top = (&raw const DOUBLE_FAULT_STACK) as u64 + DOUBLE_FAULT_STACK_SIZE as u64;
        let tss = &raw mut TSS;
        (*tss).interrupt_stacks[DOUBLE_FAULT_IST_INDEX] = stack_top;

        let (low, high) = tss_descriptor(tss as u64, size_of::<TaskStateSegment>() as u64 - 1);
        let gdt = &raw mut GDT;
        (*gdt)[3] = low;
        (*gdt)[4] = high;

        let ptr = DescriptorTablePointer {
            limit: (size_of::<[u64; 5]>() - 1) as u16,
            base: gdt as u64,
        };
        asm!("lgdt [{}]", in(reg) &ptr, options(readonly, nostack, preserves_flags));

        // CS can't be written with mov: reload it with a far return to the
        // next instruction.
        asm!(
            "push {sel}",
            "lea {tmp}, [rip + 2f]",
            "push {tmp}",
            "retfq",
            "2:",
            sel = in(reg) KERNEL_CODE as u64,
            tmp = lateout(reg) _,
            options(preserves_flags),
        );
        asm!(
            "mov ds, {0:x}", "mov es, {0:x}", "mov ss, {0:x}",
            in(reg) KERNEL_DATA,
            options(nostack, preserves_flags),
        );
        asm!("ltr {0:x}", in(reg) TSS_SELECTOR, options(nostack, preserves_flags));
    }
}

/// The current code segment selector, for tests.
pub fn current_cs() -> u16 {
    let cs: u16;
    unsafe { asm!("mov {0:x}, cs", out(reg) cs, options(nomem, nostack, preserves_flags)) };
    cs
}
