//! A fixed-size single-producer single-consumer queue that never locks.
//!
//! The keyboard interrupt handler pushes scancodes and the keyboard task pops
//! them. The handler can fire between any two instructions of the task, so a
//! lock would deadlock. Instead each side owns one index: the producer only
//! writes `tail`, the consumer only writes `head`. Release/acquire ordering
//! on those indices publishes the slot contents.
//!
//! "Single producer, single consumer" is enforced, not just documented: each
//! end is a handle that can be taken once, and pushing or popping needs
//! `&mut` access to that handle.

use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

pub struct RingBuffer<T: Copy, const N: usize> {
    slots: [UnsafeCell<MaybeUninit<T>>; N],
    /// Count of items ever popped. Written only by the consumer.
    head: AtomicUsize,
    /// Count of items ever pushed. Written only by the producer.
    tail: AtomicUsize,
    producer_taken: AtomicBool,
    consumer_taken: AtomicBool,
}

// SAFETY: a slot is only read after the producer has published it with a
// release store of `tail`, and only rewritten after the consumer has released
// it with a release store of `head`, so the two sides never touch the same slot
// at the same time.
unsafe impl<T: Copy + Send, const N: usize> Sync for RingBuffer<T, N> {}

impl<T: Copy, const N: usize> Default for RingBuffer<T, N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: Copy, const N: usize> RingBuffer<T, N> {
    pub const fn new() -> Self {
        assert!(N > 0, "capacity must be non-zero");
        RingBuffer {
            slots: [const { UnsafeCell::new(MaybeUninit::uninit()) }; N],
            head: AtomicUsize::new(0),
            tail: AtomicUsize::new(0),
            producer_taken: AtomicBool::new(false),
            consumer_taken: AtomicBool::new(false),
        }
    }

    pub const fn capacity(&self) -> usize {
        N
    }

    pub fn len(&self) -> usize {
        let tail = self.tail.load(Ordering::Acquire);
        let head = self.head.load(Ordering::Acquire);
        tail.wrapping_sub(head)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Returns the producer end, or `None` if it was already handed out.
    pub fn take_producer(&self) -> Option<Producer<'_, T, N>> {
        (!self.producer_taken.swap(true, Ordering::AcqRel)).then_some(Producer { ring: self })
    }

    /// Returns the consumer end, or `None` if it was already handed out.
    pub fn take_consumer(&self) -> Option<Consumer<'_, T, N>> {
        (!self.consumer_taken.swap(true, Ordering::AcqRel)).then_some(Consumer { ring: self })
    }
}

pub struct Producer<'a, T: Copy, const N: usize> {
    ring: &'a RingBuffer<T, N>,
}

impl<T: Copy, const N: usize> Producer<'_, T, N> {
    /// Appends `value`, or gives it back if the queue is full.
    pub fn push(&mut self, value: T) -> Result<(), T> {
        let tail = self.ring.tail.load(Ordering::Relaxed);
        let head = self.ring.head.load(Ordering::Acquire);
        if tail.wrapping_sub(head) == N {
            return Err(value);
        }
        // SAFETY: the slot at `tail` is not visible to the consumer until the
        // store below, and the consumer has finished with it (head says so).
        unsafe { (*self.ring.slots[tail % N].get()).write(value) };
        self.ring.tail.store(tail.wrapping_add(1), Ordering::Release);
        Ok(())
    }
}

pub struct Consumer<'a, T: Copy, const N: usize> {
    ring: &'a RingBuffer<T, N>,
}

impl<T: Copy, const N: usize> Consumer<'_, T, N> {
    pub fn pop(&mut self) -> Option<T> {
        let head = self.ring.head.load(Ordering::Relaxed);
        let tail = self.ring.tail.load(Ordering::Acquire);
        if head == tail {
            return None;
        }
        // SAFETY: the acquire load of `tail` makes the producer's write of
        // this slot visible, and the producer won't reuse it until we bump head.
        let value = unsafe { (*self.ring.slots[head % N].get()).assume_init() };
        self.ring.head.store(head.wrapping_add(1), Ordering::Release);
        Some(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fifo_order_and_full_queue() {
        let ring: RingBuffer<u8, 4> = RingBuffer::new();
        let mut p = ring.take_producer().unwrap();
        let mut c = ring.take_consumer().unwrap();
        assert_eq!(c.pop(), None);
        for i in 0..4 {
            p.push(i).unwrap();
        }
        assert_eq!(p.push(99), Err(99), "fifth push must be refused");
        assert_eq!(ring.len(), 4);
        assert_eq!(c.pop(), Some(0));
        p.push(4).unwrap();
        assert_eq!((c.pop(), c.pop(), c.pop(), c.pop(), c.pop()), (Some(1), Some(2), Some(3), Some(4), None));
    }

    #[test]
    fn ends_can_only_be_taken_once() {
        let ring: RingBuffer<u8, 2> = RingBuffer::new();
        let _p = ring.take_producer().unwrap();
        assert!(ring.take_producer().is_none());
        let _c = ring.take_consumer().unwrap();
        assert!(ring.take_consumer().is_none());
    }

    #[test]
    fn indices_wrap_around_many_times() {
        let ring: RingBuffer<u32, 3> = RingBuffer::new();
        let mut p = ring.take_producer().unwrap();
        let mut c = ring.take_consumer().unwrap();
        for i in 0..10_000 {
            p.push(i).unwrap();
            assert_eq!(c.pop(), Some(i));
        }
    }

    #[test]
    fn concurrent_producer_and_consumer_see_every_item_in_order() {
        static RING: RingBuffer<u64, 64> = RingBuffer::new();
        const COUNT: u64 = 200_000;
        let producer = std::thread::spawn(|| {
            let mut p = RING.take_producer().unwrap();
            for i in 0..COUNT {
                while p.push(i).is_err() {
                    std::hint::spin_loop();
                }
            }
        });
        let mut c = RING.take_consumer().unwrap();
        let mut expected = 0;
        while expected < COUNT {
            if let Some(v) = c.pop() {
                assert_eq!(v, expected);
                expected += 1;
            }
        }
        producer.join().unwrap();
    }
}
