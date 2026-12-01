//! Three heap allocators, from the simplest to the one the kernel uses.
//!
//! * [`bump::BumpAllocator`]: a pointer that only moves forward. Frees only
//!   help once *everything* is freed.
//! * [`linked_list::LinkedListAllocator`]: keeps free regions in a list sorted
//!   by address, uses first fit, and merges neighbours on free.
//! * [`fixed_block::FixedSizeBlockAllocator`]: per-size free lists for small
//!   requests (O(1) alloc and free), with the linked list as fallback.
//!
//! They all manage a range of addresses handed to `init` and implement
//! [`RawAlloc`]. [`Locked`] wraps any of them in a spinlock to get a
//! `GlobalAlloc`.

use core::alloc::{GlobalAlloc, Layout};

use crate::spin::Mutex;

pub mod bump;
pub mod fixed_block;
pub mod linked_list;

/// Rounds `addr` up to a multiple of `align`, which must be a power of two.
/// Returns `None` on overflow.
pub fn align_up(addr: usize, align: usize) -> Option<usize> {
    debug_assert!(align.is_power_of_two());
    Some(addr.checked_add(align - 1)? & !(align - 1))
}

pub trait RawAlloc {
    /// Returns a block satisfying `layout`, or null.
    ///
    /// # Safety
    /// The allocator must have been initialised with memory it may use.
    unsafe fn alloc(&mut self, layout: Layout) -> *mut u8;

    /// # Safety
    /// `ptr` must come from `alloc` on this allocator with the same `layout`.
    unsafe fn dealloc(&mut self, ptr: *mut u8, layout: Layout);
}

pub struct Locked<A> {
    inner: Mutex<A>,
}

impl<A> Locked<A> {
    pub const fn new(inner: A) -> Self {
        Locked { inner: Mutex::new(inner) }
    }

    pub fn lock(&self) -> crate::spin::MutexGuard<'_, A> {
        self.inner.lock()
    }
}

unsafe impl<A: RawAlloc + Send> GlobalAlloc for Locked<A> {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { self.inner.lock().alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { self.inner.lock().dealloc(ptr, layout) }
    }
}

/// Shared stress test: random allocations and frees, checking alignment,
/// bounds, overlap and that nobody scribbles over a live block.
#[cfg(test)]
pub(crate) mod stress {
    use super::*;

    pub struct Arena {
        pub ptr: *mut u8,
        pub size: usize,
        layout: Layout,
    }

    impl Arena {
        pub fn new(size: usize) -> Self {
            let layout = Layout::from_size_align(size, 4096).unwrap();
            let ptr = unsafe { std::alloc::alloc(layout) };
            assert!(!ptr.is_null());
            Arena { ptr, size, layout }
        }
        pub fn start(&self) -> usize {
            self.ptr as usize
        }
    }

    impl Drop for Arena {
        fn drop(&mut self) {
            unsafe { std::alloc::dealloc(self.ptr, self.layout) }
        }
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    /// Runs `rounds` random operations; returns how many allocations failed.
    pub fn run(a: &mut impl RawAlloc, arena: &Arena, rounds: usize, max_size: usize, seed: u64) -> usize {
        let mut rng = Rng(seed);
        let mut live: Vec<(*mut u8, Layout, u8)> = Vec::new();
        let mut failures = 0;
        for round in 0..rounds {
            if live.is_empty() || rng.next().is_multiple_of(2) {
                let size = 1 + (rng.next() as usize % max_size);
                let align = 1 << (rng.next() % 7); // 1..=64
                let layout = Layout::from_size_align(size, align).unwrap();
                let p = unsafe { a.alloc(layout) };
                if p.is_null() {
                    failures += 1;
                    continue;
                }
                let addr = p as usize;
                assert_eq!(addr % align, 0, "misaligned block");
                assert!(addr >= arena.start() && addr + size <= arena.start() + arena.size, "block outside the arena");
                for &(q, l, _) in &live {
                    let (qa, qe) = (q as usize, q as usize + l.size());
                    assert!(addr + size <= qa || qe <= addr, "overlapping blocks");
                }
                let tag = round as u8;
                unsafe { p.write_bytes(tag, size) };
                live.push((p, layout, tag));
            } else {
                let i = rng.next() as usize % live.len();
                let (p, layout, tag) = live.swap_remove(i);
                let bytes = unsafe { core::slice::from_raw_parts(p, layout.size()) };
                assert!(bytes.iter().all(|&b| b == tag), "a live block was overwritten");
                unsafe { a.dealloc(p, layout) };
            }
        }
        for (p, layout, tag) in live {
            let bytes = unsafe { core::slice::from_raw_parts(p, layout.size()) };
            assert!(bytes.iter().all(|&b| b == tag), "a live block was overwritten");
            unsafe { a.dealloc(p, layout) };
        }
        failures
    }
}
