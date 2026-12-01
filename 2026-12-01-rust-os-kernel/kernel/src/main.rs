//! A small x86_64 kernel, after Philipp Oppermann's "Writing an OS in Rust".
//!
//! Boot path: QEMU loads us as a Multiboot kernel -> `boot.s` switches to
//! long mode -> `kernel_main` sets up descriptor tables, memory and the heap
//! -> switches to a guarded stack -> enables interrupts -> runs either the
//! interactive shell or one of the test modes chosen by `-append test=...`.

#![no_std]
#![no_main]

extern crate alloc;

mod allocator;
mod bootinfo;
mod cpu;
mod gdt;
mod interrupts;
mod ktests;
mod memory;
mod qemu;
mod serial;
mod shell;
mod task;
mod vga_buffer;

use core::arch::{asm, global_asm};
use core::panic::PanicInfo;
use core::sync::atomic::{AtomicU8, Ordering};

use kcore::executor::Executor;
use kcore::multiboot::{BOOTLOADER_MAGIC, cmdline_value};
use kcore::vga::{Color, ColorCode};

global_asm!(include_str!("boot.s"), options(att_syntax));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
enum Mode {
    Interactive = 0,
    Suite = 1,
    ShouldPanic = 2,
    StackOverflow = 3,
    PageFault = 4,
}

static MODE: AtomicU8 = AtomicU8::new(Mode::Interactive as u8);

fn mode() -> Mode {
    match MODE.load(Ordering::SeqCst) {
        1 => Mode::Suite,
        2 => Mode::ShouldPanic,
        3 => Mode::StackOverflow,
        4 => Mode::PageFault,
        _ => Mode::Interactive,
    }
}

#[unsafe(no_mangle)]
extern "C" fn kernel_main(magic: u32, info_addr: u32) -> ! {
    serial::init();
    vga_buffer::clear();
    println!("Hello from a Rust kernel!");
    assert_eq!(magic, BOOTLOADER_MAGIC, "not loaded by a Multiboot loader");

    let boot = bootinfo::read(info_addr);
    let cmdline = bootinfo::cmdline();
    let requested = cmdline_value(cmdline.as_str(), "test");
    let mode = match requested {
        None => Mode::Interactive,
        Some("suite") => Mode::Suite,
        Some("should_panic") => Mode::ShouldPanic,
        Some("stack_overflow") => Mode::StackOverflow,
        Some("page_fault") => Mode::PageFault,
        Some(other) => {
            MODE.store(Mode::Suite as u8, Ordering::SeqCst); // so the panic exits QEMU
            panic!("unknown test mode {other:?}");
        }
    };
    MODE.store(mode as u8, Ordering::SeqCst);

    gdt::init();
    interrupts::init_idt();
    memory::init(&boot);
    memory::map_kernel_stack();
    allocator::init();

    if let Some((lower, upper)) = boot.mem_kib {
        println!("memory: {lower} KiB low, {} MiB above 1 MiB", upper / 1024);
    }
    let (kstart, kend) = bootinfo::kernel_image();
    println!(
        "kernel image: {kstart:#x}..{kend:#x}; heap at {:#x}; stack at {:#x}",
        memory::HEAP_START,
        memory::STACK_BOTTOM
    );

    // Leave the boot stack (which has no guard page) for the mapped one.
    unsafe { switch_stack(memory::STACK_TOP, main_on_kernel_stack) }
}

/// Points RSP at `top` and calls `f`, never to return.
unsafe fn switch_stack(top: u64, f: extern "C" fn() -> !) -> ! {
    unsafe {
        asm!(
            "mov rsp, {top}",
            "xor ebp, ebp",
            "call {f}",
            "ud2",
            top = in(reg) top,
            f = in(reg) f,
            options(noreturn),
        )
    }
}

extern "C" fn main_on_kernel_stack() -> ! {
    task::keyboard::init();
    interrupts::init_pics_and_timer();
    cpu::enable_interrupts();

    match mode() {
        Mode::Suite => ktests::run_suite(),
        Mode::ShouldPanic => {
            serial_println!("should_panic: about to fail an assertion");
            assert_eq!(1 + 1, 3, "deliberate failure");
            serial_println!("[failed] the assertion did not panic");
            qemu::exit(qemu::ExitCode::Failed);
        }
        Mode::StackOverflow => {
            interrupts::expect(interrupts::Expect::DoubleFault);
            serial_println!("stack_overflow: recursing until the guard page is hit");
            overflow(0);
            serial_println!("[failed] recursion returned");
            qemu::exit(qemu::ExitCode::Failed);
        }
        Mode::PageFault => {
            interrupts::expect(interrupts::Expect::PageFault);
            serial_println!("page_fault: writing to an unmapped address");
            unsafe { (0xdeadbeef000 as *mut u64).write_volatile(42) };
            serial_println!("[failed] the write did not fault");
            qemu::exit(qemu::ExitCode::Failed);
        }
        Mode::Interactive => {
            let mut executor = Executor::new();
            executor.spawn(shell::run());
            executor.spawn(shell::heartbeat());
            task::run_forever(executor)
        }
    }
}

/// Recurses until the stack runs out. `black_box` hides both the stack
/// array and the callee from the optimizer, which would otherwise turn the
/// recursion into a loop (and the test into a hang) in release builds.
#[inline(never)]
fn overflow(depth: u64) -> u64 {
    let frame = core::hint::black_box([depth; 16]);
    let next: fn(u64) -> u64 = core::hint::black_box(overflow);
    next(frame[15] + 1) + frame[0]
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    cpu::disable_interrupts();
    // The panic may have happened while a console lock was held, so write to
    // the serial port with a fresh, lock-free handle.
    let mut port = serial::SerialPort::new(0x3f8);
    use core::fmt::Write;
    match mode() {
        Mode::ShouldPanic => {
            let _ = writeln!(port, "[ok] panicked as expected: {}", info.message());
            qemu::exit(qemu::ExitCode::Success);
        }
        Mode::Interactive => {
            let _ = writeln!(port, "KERNEL PANIC: {info}");
            if let Some(mut w) = vga_buffer::WRITER.try_lock() {
                w.set_color(ColorCode::new(Color::White, Color::Red));
                let _ = writeln!(w, "KERNEL PANIC: {info}");
            }
            cpu::hlt_loop()
        }
        _ => {
            let _ = writeln!(port, "[failed]\nKERNEL PANIC: {info}");
            qemu::exit(qemu::ExitCode::Failed);
        }
    }
}
