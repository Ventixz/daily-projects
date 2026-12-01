//! The Interrupt Descriptor Table, the 8259 PICs, the PIT, and the Rust side
//! of every interrupt.
//!
//! Vectors 0-31 are CPU exceptions. The two 8259 PICs deliver hardware IRQs
//! 0-15; out of the box they would use vectors 8-15, colliding with
//! exceptions (IRQ 0, the timer, would look like a double fault), so `init`
//! remaps them to 32-47.
//!
//! All 48 IDT entries point at the assembly stubs in `isr.s`, which save the
//! registers and call [`interrupt_dispatch`] with an [`InterruptFrame`]. That
//! means no unstable `extern "x86-interrupt"` functions: this builds on
//! stable Rust.

use core::arch::{asm, global_asm};
use core::mem::size_of;
use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};

use crate::cpu::{inb, io_wait, outb, read_cr2};
use crate::gdt;
use crate::qemu::{self, ExitCode};

global_asm!(include_str!("isr.s"), options(att_syntax));

unsafe extern "C" {
    static isr_stub_table: [u64; STUB_COUNT];
}

const STUB_COUNT: usize = 48;
pub const PIC1_OFFSET: u8 = 32;
pub const PIC2_OFFSET: u8 = PIC1_OFFSET + 8;
pub const TIMER_VECTOR: u64 = PIC1_OFFSET as u64;
pub const KEYBOARD_VECTOR: u64 = PIC1_OFFSET as u64 + 1;
pub const TIMER_HZ: u32 = 100;

/// Everything the stub and the CPU pushed, lowest address first.
#[repr(C)]
#[derive(Debug)]
pub struct InterruptFrame {
    pub r15: u64,
    pub r14: u64,
    pub r13: u64,
    pub r12: u64,
    pub r11: u64,
    pub r10: u64,
    pub r9: u64,
    pub r8: u64,
    pub rbp: u64,
    pub rdi: u64,
    pub rsi: u64,
    pub rdx: u64,
    pub rcx: u64,
    pub rbx: u64,
    pub rax: u64,
    pub vector: u64,
    pub error_code: u64,
    pub rip: u64,
    pub cs: u64,
    pub rflags: u64,
    pub rsp: u64,
    pub ss: u64,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct IdtEntry {
    offset_low: u16,
    selector: u16,
    ist: u8,
    type_attr: u8,
    offset_mid: u16,
    offset_high: u32,
    _zero: u32,
}

impl IdtEntry {
    const fn missing() -> Self {
        IdtEntry {
            offset_low: 0,
            selector: 0,
            ist: 0,
            type_attr: 0,
            offset_mid: 0,
            offset_high: 0,
            _zero: 0,
        }
    }

    fn new(handler: u64, ist: u8) -> Self {
        IdtEntry {
            offset_low: handler as u16,
            selector: gdt::KERNEL_CODE,
            ist,
            // present, DPL 0, type 0xE = 64-bit interrupt gate (IF is cleared on entry)
            type_attr: 0x8e,
            offset_mid: (handler >> 16) as u16,
            offset_high: (handler >> 32) as u32,
            _zero: 0,
        }
    }
}

static mut IDT: [IdtEntry; 256] = [IdtEntry::missing(); 256];

#[repr(C, packed(2))]
struct IdtPointer {
    limit: u16,
    base: u64,
}

pub fn init_idt() {
    unsafe {
        let idt = &raw mut IDT;
        for (vector, &stub) in isr_stub_table.iter().enumerate() {
            let ist = if vector == 8 { gdt::DOUBLE_FAULT_IST_INDEX as u8 + 1 } else { 0 };
            (*idt)[vector] = IdtEntry::new(stub, ist);
        }
        let ptr = IdtPointer {
            limit: (size_of::<[IdtEntry; 256]>() - 1) as u16,
            base: idt as u64,
        };
        asm!("lidt [{}]", in(reg) &ptr, options(readonly, nostack, preserves_flags));
    }
}

// ---- 8259 PIC and 8253/8254 PIT --------------------------------------------

const PIC1_CMD: u16 = 0x20;
const PIC1_DATA: u16 = 0x21;
const PIC2_CMD: u16 = 0xa0;
const PIC2_DATA: u16 = 0xa1;
const EOI: u8 = 0x20;

/// Remaps both PICs to vectors 32-47 and unmasks only the timer (IRQ 0) and
/// keyboard (IRQ 1), then sets the timer to `TIMER_HZ`.
pub fn init_pics_and_timer() {
    unsafe {
        // ICW1: start initialisation, expect ICW4.
        outb(PIC1_CMD, 0x11);
        io_wait();
        outb(PIC2_CMD, 0x11);
        io_wait();
        // ICW2: vector offsets.
        outb(PIC1_DATA, PIC1_OFFSET);
        io_wait();
        outb(PIC2_DATA, PIC2_OFFSET);
        io_wait();
        // ICW3: the secondary PIC hangs off IRQ 2 of the primary.
        outb(PIC1_DATA, 1 << 2);
        io_wait();
        outb(PIC2_DATA, 2);
        io_wait();
        // ICW4: 8086 mode.
        outb(PIC1_DATA, 0x01);
        io_wait();
        outb(PIC2_DATA, 0x01);
        io_wait();
        // Masks: a set bit disables that IRQ.
        outb(PIC1_DATA, !0b0000_0011);
        outb(PIC2_DATA, 0xff);

        // PIT channel 0, lobyte/hibyte, mode 3 (square wave). It counts down
        // from the divisor at 1.193182 MHz and raises IRQ 0 at zero.
        let divisor = (1_193_182 / TIMER_HZ) as u16;
        outb(0x43, 0x36);
        outb(0x40, divisor as u8);
        outb(0x40, (divisor >> 8) as u8);
    }
}

fn end_of_interrupt(vector: u64) {
    unsafe {
        if vector >= PIC2_OFFSET as u64 {
            outb(PIC2_CMD, EOI);
        }
        outb(PIC1_CMD, EOI);
    }
}

/// A spurious IRQ 7/15 happens when an IRQ goes away before the CPU
/// acknowledges it. The PIC then reports its lowest-priority line but the
/// in-service bit is clear, and it must not get an EOI.
fn is_spurious(vector: u64) -> bool {
    let (cmd, bit) = match vector - PIC1_OFFSET as u64 {
        7 => (PIC1_CMD, 7),
        15 => (PIC2_CMD, 7),
        _ => return false,
    };
    unsafe {
        outb(cmd, 0x0b); // OCW3: next read returns the in-service register
        inb(cmd) & (1 << bit) == 0
    }
}

// ---- Dispatch ---------------------------------------------------------------

pub static TICKS: AtomicU64 = AtomicU64::new(0);
pub static BREAKPOINTS: AtomicU64 = AtomicU64::new(0);
pub static SPURIOUS: AtomicU64 = AtomicU64::new(0);

/// Lets a test say "the next fault of this kind is the point".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Expect {
    Nothing = 0,
    PageFault = 1,
    DoubleFault = 2,
}

static EXPECT: AtomicU8 = AtomicU8::new(Expect::Nothing as u8);

pub fn expect(e: Expect) {
    EXPECT.store(e as u8, Ordering::SeqCst);
}

fn expected(e: Expect) -> bool {
    EXPECT.load(Ordering::SeqCst) == e as u8
}

pub fn ticks() -> u64 {
    TICKS.load(Ordering::Relaxed)
}

const EXCEPTION_NAMES: [&str; 32] = [
    "DIVIDE ERROR",
    "DEBUG",
    "NMI",
    "BREAKPOINT",
    "OVERFLOW",
    "BOUND RANGE EXCEEDED",
    "INVALID OPCODE",
    "DEVICE NOT AVAILABLE",
    "DOUBLE FAULT",
    "COPROCESSOR SEGMENT OVERRUN",
    "INVALID TSS",
    "SEGMENT NOT PRESENT",
    "STACK-SEGMENT FAULT",
    "GENERAL PROTECTION FAULT",
    "PAGE FAULT",
    "RESERVED",
    "x87 FLOATING-POINT",
    "ALIGNMENT CHECK",
    "MACHINE CHECK",
    "SIMD FLOATING-POINT",
    "VIRTUALIZATION",
    "CONTROL PROTECTION",
    "RESERVED",
    "RESERVED",
    "RESERVED",
    "RESERVED",
    "RESERVED",
    "RESERVED",
    "HYPERVISOR INJECTION",
    "VMM COMMUNICATION",
    "SECURITY",
    "RESERVED",
];

#[unsafe(no_mangle)]
extern "C" fn interrupt_dispatch(frame: &mut InterruptFrame) {
    match frame.vector {
        3 => {
            BREAKPOINTS.fetch_add(1, Ordering::SeqCst);
            crate::println!("EXCEPTION: BREAKPOINT at {:#x}", frame.rip);
            // RIP already points past the one-byte int3: just return.
        }
        8 => double_fault(frame),
        14 => page_fault(frame),
        v @ 0..=31 => {
            panic!(
                "EXCEPTION: {} (vector {v}, error code {:#x}) at {:#x}\n{:#x?}",
                EXCEPTION_NAMES[v as usize], frame.error_code, frame.rip, frame
            );
        }
        TIMER_VECTOR => {
            let now = TICKS.fetch_add(1, Ordering::Relaxed) + 1;
            crate::task::timer::on_tick(now);
            end_of_interrupt(TIMER_VECTOR);
        }
        KEYBOARD_VECTOR => {
            // The scancode must be read or the controller sends no more.
            let scancode = unsafe { inb(0x60) };
            crate::task::keyboard::on_scancode(scancode);
            end_of_interrupt(KEYBOARD_VECTOR);
        }
        v @ 32..=47 => {
            if is_spurious(v) {
                SPURIOUS.fetch_add(1, Ordering::Relaxed);
                if v == 47 {
                    // The primary PIC did see IRQ 2 (the cascade) for real.
                    unsafe { outb(PIC1_CMD, EOI) };
                }
            } else {
                end_of_interrupt(v);
            }
        }
        v => panic!("interrupt on vector {v}, which has no IDT entry"),
    }
}

fn double_fault(frame: &InterruptFrame) -> ! {
    crate::println!("EXCEPTION: DOUBLE FAULT at {:#x}, rsp {:#x}", frame.rip, frame.rsp);
    if expected(Expect::DoubleFault) {
        crate::serial_println!("[ok] double fault handled on the IST stack");
        qemu::exit(ExitCode::Success);
    }
    // A double fault is an abort: there is nothing to return to.
    panic!("double fault\n{:#x?}", frame);
}

fn page_fault(frame: &InterruptFrame) {
    let addr = read_cr2();
    let e = frame.error_code;
    let what = if e & 1 != 0 { "protection violation" } else { "page not present" };
    let access = if e & 0x10 != 0 {
        "instruction fetch"
    } else if e & 2 != 0 {
        "write"
    } else {
        "read"
    };
    crate::println!("EXCEPTION: PAGE FAULT: {what} on {access} of CR2={addr:#x} at rip {:#x}", frame.rip);
    if expected(Expect::PageFault) {
        crate::serial_println!("[ok] page fault reported");
        qemu::exit(ExitCode::Success);
    }
    panic!("unhandled page fault (error code {e:#x})");
}
