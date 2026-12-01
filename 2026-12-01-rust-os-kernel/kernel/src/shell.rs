//! A small command line, running as an async task on keyboard input.

use alloc::string::String;
use core::sync::atomic::Ordering;

use kcore::scancode::{DecodedKey, Keyboard};
use kcore::vga::{Color, ColorCode};

use crate::interrupts::{TIMER_HZ, ticks};
use crate::task::keyboard::{DROPPED, ScancodeStream};
use crate::task::timer::sleep;
use crate::{allocator, memory, print, println, qemu, vga_buffer};

const PROMPT: &str = "> ";
const MAX_LINE: usize = 72;

pub async fn run() {
    let mut scancodes = ScancodeStream::new();
    let mut keyboard = Keyboard::new();
    let mut line = String::new();
    println!("Type `help` for a list of commands.");
    print!("{PROMPT}");
    loop {
        let byte = scancodes.next().await;
        match keyboard.process_byte(byte) {
            Some(DecodedKey::Unicode('\n')) => {
                println!();
                execute(line.trim());
                line.clear();
                print!("{PROMPT}");
            }
            Some(DecodedKey::Unicode('\x08')) => {
                if line.pop().is_some() {
                    print!("\x08");
                }
            }
            Some(DecodedKey::Unicode(c)) if (' '..='~').contains(&c) && line.len() < MAX_LINE => {
                line.push(c);
                print!("{c}");
            }
            _ => {}
        }
    }
}

fn execute(line: &str) {
    let (cmd, arg) = line.split_once(' ').map_or((line, ""), |(c, a)| (c, a.trim()));
    match cmd {
        "" => {}
        "help" => {
            println!("help              this list");
            println!("uptime            ticks and seconds since boot");
            println!("mem               frame and heap usage");
            println!("translate <hex>   walk the page tables for a virtual address");
            println!("echo <text>       print text");
            println!("int3              trigger a breakpoint exception (and return)");
            println!("clear             clear the screen");
            println!("exit              power off (leave QEMU)");
        }
        "uptime" => {
            let t = ticks();
            println!("{t} ticks = {}.{:02} s at {TIMER_HZ} Hz", t / TIMER_HZ as u64, t % TIMER_HZ as u64);
        }
        "mem" => {
            let (used, free) = memory::frame_stats();
            let h = allocator::stats();
            println!("frames: {used} allocated, {free} free (4 KiB each)");
            println!(
                "heap: {} of {} KiB free in the fallback list ({} regions)",
                h.fallback_free / 1024,
                memory::HEAP_SIZE / 1024,
                h.fallback_regions
            );
            println!("heap: cached blocks per class 8..2048: {:?}", h.cached);
            println!("keyboard: {} scancodes dropped", DROPPED.load(Ordering::Relaxed));
        }
        "translate" => match u64::from_str_radix(arg.trim_start_matches("0x"), 16) {
            Ok(virt) => match memory::translate(virt) {
                Some(t) => println!("{virt:#x} -> {:#x} ({:?} page, flags {:#x})", t.phys, t.size, t.flags),
                None => println!("{virt:#x} is not mapped"),
            },
            Err(_) => println!("usage: translate <hex address>"),
        },
        "echo" => println!("{arg}"),
        "int3" => unsafe { core::arch::asm!("int3") },
        "clear" => vga_buffer::clear(),
        "exit" => {
            println!("bye");
            qemu::exit(qemu::ExitCode::Success);
        }
        other => println!("unknown command: {other}"),
    }
}

/// Shows the uptime in the top-right corner once a second.
pub async fn heartbeat() {
    let color = ColorCode::new(Color::Black, Color::LightGray);
    loop {
        let secs = ticks() / TIMER_HZ as u64;
        vga_buffer::write_status(format_args!(" up {:>4}s ", secs), color);
        sleep(TIMER_HZ as u64).await;
    }
}
