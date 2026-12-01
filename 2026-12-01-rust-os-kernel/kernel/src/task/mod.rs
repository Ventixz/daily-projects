//! Async tasks: the kernel's run loop around kcore's executor, plus the
//! interrupt-driven futures (keyboard input, timer sleeps).

pub mod keyboard;
pub mod timer;

use kcore::executor::Executor;

use crate::cpu::{disable_interrupts, enable_interrupts, enable_interrupts_and_hlt};

/// When nothing is ready, halt until the next interrupt. Interrupts are
/// switched off while checking so that a wake-up can't land between "no
/// task is ready" and `hlt`, which would leave us asleep until the next
/// timer tick.
fn idle(executor: &Executor) {
    disable_interrupts();
    if executor.has_ready() {
        enable_interrupts();
    } else {
        enable_interrupts_and_hlt();
    }
}

pub fn run_forever(mut executor: Executor) -> ! {
    loop {
        executor.run_ready();
        idle(&executor);
    }
}

pub fn run_until_empty(executor: &mut Executor) {
    while !executor.is_empty() {
        executor.run_ready();
        if !executor.is_empty() {
            idle(executor);
        }
    }
}
