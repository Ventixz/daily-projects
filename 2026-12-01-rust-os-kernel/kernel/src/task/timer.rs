//! `sleep(ticks)`: a future the timer interrupt wakes.
//!
//! Sleepers park their waker and deadline in a fixed table (no allocation in
//! the interrupt handler). On every tick the handler wakes the ones whose
//! deadline has passed. If the table is full, a sleeper falls back to
//! waking itself every time it is polled, which is wasteful but correct.

use core::future::Future;
use core::pin::Pin;
use core::task::{Context, Poll, Waker};

use kcore::spin::Mutex;

use crate::cpu::without_interrupts;
use crate::interrupts::ticks;

const SLOTS: usize = 16;

static SLEEPERS: Mutex<[Option<(u64, Waker)>; SLOTS]> = Mutex::new([const { None }; SLOTS]);

pub fn on_tick(now: u64) {
    if let Some(table) = SLEEPERS.try_lock() {
        for (deadline, waker) in table.iter().flatten() {
            if *deadline <= now {
                waker.wake_by_ref();
            }
        }
    }
}

pub struct Sleep {
    deadline: u64,
    slot: Option<usize>,
}

pub fn sleep(ticks_from_now: u64) -> Sleep {
    Sleep {
        deadline: ticks() + ticks_from_now,
        slot: None,
    }
}

impl Sleep {
    fn release(&mut self) {
        if let Some(i) = self.slot.take() {
            // Dropping the stored waker here, with interrupts off and outside
            // the handler, keeps deallocation out of interrupt context.
            without_interrupts(|| SLEEPERS.lock()[i] = None);
        }
    }
}

impl Future for Sleep {
    type Output = ();

    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {
        if ticks() >= self.deadline {
            self.release();
            return Poll::Ready(());
        }
        let deadline = self.deadline;
        let slot = self.slot;
        let stored = without_interrupts(|| {
            let mut table = SLEEPERS.lock();
            let i = slot.or_else(|| table.iter().position(Option::is_none))?;
            table[i] = Some((deadline, cx.waker().clone()));
            Some(i)
        });
        match stored {
            Some(i) => self.slot = Some(i),
            None => cx.waker().wake_by_ref(), // table full: poll again soon
        }
        // The tick may have happened while we were registering.
        if ticks() >= self.deadline {
            self.release();
            return Poll::Ready(());
        }
        Poll::Pending
    }
}

impl Drop for Sleep {
    fn drop(&mut self) {
        self.release();
    }
}

pub fn active_sleepers() -> usize {
    without_interrupts(|| SLEEPERS.lock().iter().filter(|s| s.is_some()).count())
}
