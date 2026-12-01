//! Keyboard input as an async stream.
//!
//! The interrupt handler does as little as possible: push the scancode into
//! a lock-free ring buffer and wake whoever is waiting. Decoding and
//! everything else happens in a task, with interrupts on.

use core::future::poll_fn;
use core::sync::atomic::{AtomicU64, Ordering};
use core::task::{Poll, Waker};

use kcore::ring::{Consumer, Producer, RingBuffer};
use kcore::spin::Mutex;

use crate::cpu::without_interrupts;

const CAPACITY: usize = 128;

static QUEUE: RingBuffer<u8, CAPACITY> = RingBuffer::new();
static PRODUCER: Mutex<Option<Producer<'static, u8, CAPACITY>>> = Mutex::new(None);
static WAKER: Mutex<Option<Waker>> = Mutex::new(None);
pub static DROPPED: AtomicU64 = AtomicU64::new(0);

/// Called from the keyboard interrupt handler (and from tests).
pub fn on_scancode(scancode: u8) {
    // try_lock: if someone else is in the middle of a push we drop the byte
    // rather than deadlock. Only interrupt context pushes after `init`, so in
    // practice this always succeeds.
    match PRODUCER.try_lock() {
        Some(mut guard) => match guard.as_mut() {
            Some(p) => {
                if p.push(scancode).is_err() {
                    DROPPED.fetch_add(1, Ordering::Relaxed);
                }
            }
            None => return, // not initialised yet: nobody is listening
        },
        None => {
            DROPPED.fetch_add(1, Ordering::Relaxed);
            return;
        }
    }
    // The waker is only replaced with interrupts off, so this can't contend
    // with normal code. wake_by_ref sets a flag: no allocation, no lock.
    if let Some(guard) = WAKER.try_lock()
        && let Some(w) = guard.as_ref()
    {
        w.wake_by_ref();
    }
}

pub fn init() {
    let producer = QUEUE.take_producer().expect("keyboard::init called twice");
    without_interrupts(|| *PRODUCER.lock() = Some(producer));
}

pub struct ScancodeStream {
    consumer: Consumer<'static, u8, CAPACITY>,
}

impl ScancodeStream {
    /// There is one keyboard, so there can be one stream.
    pub fn new() -> Self {
        ScancodeStream {
            consumer: QUEUE.take_consumer().expect("only one ScancodeStream may exist"),
        }
    }

    pub fn try_next(&mut self) -> Option<u8> {
        self.consumer.pop()
    }

    pub async fn next(&mut self) -> u8 {
        poll_fn(|cx| {
            if let Some(b) = self.consumer.pop() {
                return Poll::Ready(b);
            }
            without_interrupts(|| {
                let mut slot = WAKER.lock();
                if !slot.as_ref().is_some_and(|w| w.will_wake(cx.waker())) {
                    *slot = Some(cx.waker().clone());
                }
            });
            // A scancode may have arrived after the first check but before
            // the waker was stored; check again so it isn't stranded.
            match self.consumer.pop() {
                Some(b) => Poll::Ready(b),
                None => Poll::Pending,
            }
        })
        .await
    }
}
