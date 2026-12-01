//! Tests that need the real machine: they run inside the kernel, in QEMU,
//! and report over the serial port. Boot with `-append test=suite`.
//!
//! The runner on the host checks QEMU's exit status and the serial output.
//! Tests that must crash the kernel to pass (a stack overflow, a page fault,
//! a panic) each get their own boot with their own `test=` mode; see main.rs.

use alloc::boxed::Box;
use alloc::format;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::sync::atomic::Ordering;

use kcore::executor::{Executor, yield_now};
use kcore::paging::{PAGE_SIZE, PageSize, flags};
use kcore::scancode::{DecodedKey, Keyboard};

use crate::bootinfo::kernel_image;
use crate::interrupts::{BREAKPOINTS, ticks};
use crate::memory::{self, HEAP_SIZE, HEAP_START, STACK_BOTTOM, STACK_GUARD, STACK_TOP};
use crate::task::{self, keyboard, timer};
use crate::{cpu, gdt, println, qemu, serial_print, serial_println, vga_buffer};

const TESTS: &[(&str, fn())] = &[
    ("gdt_and_tss_are_loaded", gdt_and_tss_are_loaded),
    ("println_reaches_the_vga_buffer", println_reaches_the_vga_buffer),
    ("vga_survives_heavy_scrolling", vga_survives_heavy_scrolling),
    ("breakpoint_exception_returns", breakpoint_exception_returns),
    ("timer_interrupts_tick", timer_interrupts_tick),
    ("running_on_the_guarded_stack", running_on_the_guarded_stack),
    ("identity_map_translates_to_itself", identity_map_translates_to_itself),
    (
        "heap_is_mapped_with_4k_pages_outside_the_kernel",
        heap_is_mapped_with_4k_pages_outside_the_kernel,
    ),
    ("map_write_unmap_a_page", map_write_unmap_a_page),
    ("remapping_a_page_flushes_the_tlb", remapping_a_page_flushes_the_tlb),
    ("frames_are_distinct_and_aligned", frames_are_distinct_and_aligned),
    ("box_and_vec", box_and_vec),
    ("heap_memory_is_reused", heap_memory_is_reused),
    ("large_allocation_uses_the_fallback", large_allocation_uses_the_fallback),
    ("rc_and_format", rc_and_format),
    ("async_tasks_interleave", async_tasks_interleave),
    ("ready_tasks_do_not_wait_for_the_timer", ready_tasks_do_not_wait_for_the_timer),
    ("sleep_is_woken_by_the_timer_interrupt", sleep_is_woken_by_the_timer_interrupt),
    ("keyboard_stream_decodes_queued_scancodes", keyboard_stream_decodes_queued_scancodes),
];

pub fn run_suite() -> ! {
    serial_println!("running {} kernel tests", TESTS.len());
    for (name, test) in TESTS {
        serial_print!("{name}... ");
        test();
        serial_println!("[ok]");
    }
    serial_println!("all {} kernel tests passed", TESTS.len());
    qemu::exit(qemu::ExitCode::Success);
}

fn gdt_and_tss_are_loaded() {
    assert_eq!(gdt::current_cs(), gdt::KERNEL_CODE);
    let tr: u16;
    unsafe { core::arch::asm!("str {0:x}", out(reg) tr) };
    assert_eq!(tr, gdt::TSS_SELECTOR);
}

fn println_reaches_the_vga_buffer() {
    println!("vga marker 8d2f");
    let line = vga_buffer::last_line();
    assert!(line.starts_with(b"vga marker 8d2f"), "last line was {:?}", core::str::from_utf8(&line));
}

fn vga_survives_heavy_scrolling() {
    use core::fmt::Write;
    for i in 0..500 {
        cpu::without_interrupts(|| writeln!(vga_buffer::WRITER.lock(), "scroll line {i}").unwrap());
    }
    assert!(vga_buffer::last_line().starts_with(b"scroll line 499"));
}

fn breakpoint_exception_returns() {
    let before = BREAKPOINTS.load(Ordering::SeqCst);
    unsafe { core::arch::asm!("int3") };
    assert_eq!(BREAKPOINTS.load(Ordering::SeqCst), before + 1);
}

fn timer_interrupts_tick() {
    assert!(cpu::interrupts_enabled());
    let start = ticks();
    let mut halts = 0;
    while ticks() < start + 5 {
        cpu::hlt();
        halts += 1;
        assert!(halts < 1000, "the timer stopped ticking");
    }
}

fn running_on_the_guarded_stack() {
    let marker = 0u64;
    let rsp = &marker as *const u64 as u64;
    assert!((STACK_BOTTOM..STACK_TOP).contains(&rsp), "stack pointer {rsp:#x}");
    assert!(memory::translate(STACK_GUARD).is_none());
}

fn identity_map_translates_to_itself() {
    let vga = memory::translate(0xb8000).unwrap();
    assert_eq!((vga.phys, vga.size), (0xb8000, PageSize::Size2M));
    let code = run_suite as *const () as u64;
    assert_eq!(memory::translate(code).unwrap().phys, code);
    assert!(memory::translate(1 << 30).is_none(), "only the first GiB is identity-mapped");
    assert!(memory::translate(0x8000_0000_0000).is_none(), "non-canonical");
}

fn heap_is_mapped_with_4k_pages_outside_the_kernel() {
    let (kstart, kend) = kernel_image();
    let mut frames = Vec::new();
    for page in [0, 1, HEAP_SIZE / PAGE_SIZE - 1] {
        let t = memory::translate(HEAP_START + page * PAGE_SIZE).unwrap();
        assert_eq!(t.size, PageSize::Size4K);
        assert!(t.flags & flags::WRITABLE != 0);
        assert!(t.phys >= 0x10_0000 && !(kstart..kend).contains(&t.phys), "heap frame {:#x}", t.phys);
        frames.push(t.phys);
    }
    assert!(memory::translate(HEAP_START + HEAP_SIZE).is_none());
    frames.dedup();
    assert_eq!(frames.len(), 3);
}

fn map_write_unmap_a_page() {
    let virt = 0x6666_0000_0000u64;
    memory::map_range(virt, 1, flags::WRITABLE).unwrap();
    let p = virt as *mut u64;
    unsafe {
        p.write_volatile(0xdead_beef_cafe);
        p.add(511).write_volatile(7);
        assert_eq!(p.read_volatile(), 0xdead_beef_cafe);
    }
    let frame = memory::translate(virt).unwrap().phys;
    // Read the same memory through the identity map.
    assert_eq!(unsafe { (frame as *const u64).read_volatile() }, 0xdead_beef_cafe);
    assert_eq!(memory::unmap(virt), Some(frame));
    assert!(memory::translate(virt).is_none());
}

fn remapping_a_page_flushes_the_tlb() {
    let virt = 0x6666_0000_1000u64;
    let p = virt as *mut u64;
    let (first, second) = (memory::allocate_frame().unwrap(), memory::allocate_frame().unwrap());
    unsafe { (second as *mut u64).write_volatile(0x2222) };
    memory::map_to(virt, first, flags::WRITABLE).unwrap();
    unsafe { p.write_volatile(0x1111) }; // the CPU now caches virt -> first
    assert_eq!(memory::unmap(virt), Some(first));
    memory::map_to(virt, second, flags::WRITABLE).unwrap();
    assert_eq!(unsafe { p.read_volatile() }, 0x2222, "a stale TLB entry still points at the old frame");
    memory::unmap(virt);
}

fn frames_are_distinct_and_aligned() {
    let (used_before, free_before) = memory::frame_stats();
    let a = memory::allocate_frame().unwrap();
    let b = memory::allocate_frame().unwrap();
    assert_ne!(a, b);
    assert_eq!((a % PAGE_SIZE, b % PAGE_SIZE), (0, 0));
    assert_eq!(memory::frame_stats(), (used_before + 2, free_before - 2));
}

fn box_and_vec() {
    let b = Box::new(41);
    assert_eq!(*b + 1, 42);
    let v: Vec<u64> = (0..1000).collect();
    assert_eq!(v.iter().sum::<u64>(), 999 * 1000 / 2);
    let addr = &*b as *const i32 as u64;
    assert!((HEAP_START..HEAP_START + HEAP_SIZE).contains(&addr));
}

fn heap_memory_is_reused() {
    let long_lived = Box::new(1u64);
    // Twice as many bytes as the heap holds in total: only works if freed
    // blocks are handed out again.
    for i in 0..2 * HEAP_SIZE / 8 {
        let x = Box::new(i);
        assert_eq!(*x, i);
    }
    assert_eq!(*long_lived, 1);
}

fn large_allocation_uses_the_fallback() {
    for _ in 0..3 {
        let v = alloc::vec![0xabu8; 600 * 1024];
        assert!(v.iter().all(|&b| b == 0xab));
    }
}

fn rc_and_format() {
    let a = Rc::new(RefCell::new(Vec::new()));
    let b = Rc::clone(&a);
    b.borrow_mut().push(format!("{} {}", "hello", 42));
    assert_eq!(Rc::strong_count(&a), 2);
    assert_eq!(a.borrow()[0], "hello 42");
}

fn async_tasks_interleave() {
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut ex = Executor::new();
    for id in 0..3u8 {
        let log = Rc::clone(&log);
        ex.spawn(async move {
            for step in 0..2u8 {
                log.borrow_mut().push((id, step));
                yield_now().await;
            }
        });
    }
    task::run_until_empty(&mut ex);
    assert_eq!(*log.borrow(), [(0, 0), (1, 0), (2, 0), (0, 1), (1, 1), (2, 1)]);
}

fn ready_tasks_do_not_wait_for_the_timer() {
    // 300 polls of always-ready tasks take microseconds. If the run loop
    // halted while work was ready, each round would wait for a timer tick.
    let mut ex = Executor::new();
    for _ in 0..3 {
        ex.spawn(async {
            for _ in 0..100 {
                yield_now().await;
            }
        });
    }
    let start = ticks();
    task::run_until_empty(&mut ex);
    let elapsed = ticks() - start;
    assert!(elapsed < 10, "took {elapsed} ticks");
}

fn sleep_is_woken_by_the_timer_interrupt() {
    let order = Rc::new(RefCell::new(Vec::new()));
    let mut ex = Executor::new();
    let start = ticks();
    for (name, delay) in [("slow", 20u64), ("fast", 5)] {
        let order = Rc::clone(&order);
        ex.spawn(async move {
            timer::sleep(delay).await;
            order.borrow_mut().push((name, ticks()));
        });
    }
    task::run_until_empty(&mut ex);
    let order = order.borrow();
    assert_eq!(order[0].0, "fast");
    assert_eq!(order[1].0, "slow");
    assert!(order[0].1 >= start + 5 && order[1].1 >= start + 20);
    assert!(
        ex.total_polls() < 20,
        "tasks were polled {} times: they should sleep, not spin",
        ex.total_polls()
    );
    assert_eq!(timer::active_sleepers(), 0);
}

fn keyboard_stream_decodes_queued_scancodes() {
    let mut stream = keyboard::ScancodeStream::new();
    while stream.try_next().is_some() {}
    // Shift down, h, Shift up, i, Enter: as if the interrupt handler ran.
    for sc in [0x2a, 0x23, 0xa3, 0xaa, 0x17, 0x97, 0x1c] {
        keyboard::on_scancode(sc);
    }
    let typed = Rc::new(RefCell::new(alloc::string::String::new()));
    let mut ex = Executor::new();
    {
        let typed = Rc::clone(&typed);
        ex.spawn(async move {
            let mut kb = Keyboard::new();
            loop {
                if let Some(DecodedKey::Unicode(c)) = kb.process_byte(stream.next().await) {
                    if c == '\n' {
                        break;
                    }
                    typed.borrow_mut().push(c);
                }
            }
        });
    }
    task::run_until_empty(&mut ex);
    assert_eq!(*typed.borrow(), "Hi");
}
