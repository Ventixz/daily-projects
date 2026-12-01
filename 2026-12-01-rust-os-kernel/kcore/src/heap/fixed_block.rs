//! Size classes in front of a general allocator.
//!
//! Most kernel allocations are small. For each power-of-two size from 8 to
//! 2048 bytes we keep a free list of blocks of exactly that size. Allocating
//! pops a block, freeing pushes it back: no search, no merging. Requests
//! bigger than 2048 bytes (or with bigger alignment) go to the linked-list
//! allocator, as do the first allocations of each size.
//!
//! The cost is internal fragmentation: a 65-byte request uses a 128-byte block.

use core::alloc::Layout;
use core::mem::size_of;
use core::ptr;

use super::RawAlloc;
use super::linked_list::LinkedListAllocator;

/// Block sizes double each time, and each block is aligned to its size, so a
/// class satisfies any alignment up to its size.
pub const BLOCK_SIZES: [usize; 9] = [8, 16, 32, 64, 128, 256, 512, 1024, 2048];

struct BlockNode {
    next: *mut BlockNode,
}

const _: () = assert!(size_of::<BlockNode>() <= BLOCK_SIZES[0]);

pub struct FixedSizeBlockAllocator {
    heads: [*mut BlockNode; BLOCK_SIZES.len()],
    fallback: LinkedListAllocator,
}

// SAFETY: the free lists are only reachable through `&mut self`.
unsafe impl Send for FixedSizeBlockAllocator {}

impl Default for FixedSizeBlockAllocator {
    fn default() -> Self {
        Self::new()
    }
}

/// Which size class serves `layout`, or `None` for the fallback.
pub fn class_of(layout: Layout) -> Option<usize> {
    let required = layout.size().max(layout.align());
    BLOCK_SIZES.iter().position(|&s| s >= required)
}

impl FixedSizeBlockAllocator {
    pub const fn new() -> Self {
        FixedSizeBlockAllocator {
            heads: [ptr::null_mut(); BLOCK_SIZES.len()],
            fallback: LinkedListAllocator::new(),
        }
    }

    /// # Safety
    /// As for [`LinkedListAllocator::init`].
    pub unsafe fn init(&mut self, start: usize, size: usize) {
        unsafe { self.fallback.init(start, size) }
    }

    /// Number of cached free blocks in each size class.
    pub fn cached(&self) -> [usize; BLOCK_SIZES.len()] {
        let mut out = [0; BLOCK_SIZES.len()];
        for (i, &head) in self.heads.iter().enumerate() {
            let mut cur = head;
            while !cur.is_null() {
                out[i] += 1;
                // SAFETY: nodes in the list are valid free blocks.
                cur = unsafe { (*cur).next };
            }
        }
        out
    }

    /// Free bytes and region count of the fallback allocator.
    pub fn fallback_stats(&self) -> (usize, usize) {
        self.fallback.stats()
    }
}

impl RawAlloc for FixedSizeBlockAllocator {
    unsafe fn alloc(&mut self, layout: Layout) -> *mut u8 {
        match class_of(layout) {
            Some(i) => {
                let head = self.heads[i];
                if head.is_null() {
                    let size = BLOCK_SIZES[i];
                    let block = Layout::from_size_align(size, size).unwrap();
                    unsafe { self.fallback.alloc(block) }
                } else {
                    // SAFETY: head is a valid free block of this class.
                    self.heads[i] = unsafe { (*head).next };
                    head.cast()
                }
            }
            None => unsafe { self.fallback.alloc(layout) },
        }
    }

    unsafe fn dealloc(&mut self, ptr: *mut u8, layout: Layout) {
        match class_of(layout) {
            Some(i) => {
                let node = ptr.cast::<BlockNode>();
                // SAFETY: the block is at least 8 bytes and 8-aligned, and it
                // is ours again now that the caller freed it.
                unsafe { node.write(BlockNode { next: self.heads[i] }) };
                self.heads[i] = node;
            }
            None => unsafe { self.fallback.dealloc(ptr, layout) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::stress::{Arena, run};
    use super::*;

    fn layout(size: usize, align: usize) -> Layout {
        Layout::from_size_align(size, align).unwrap()
    }

    #[test]
    fn size_classes() {
        assert_eq!(class_of(layout(1, 1)), Some(0));
        assert_eq!(class_of(layout(8, 8)), Some(0));
        assert_eq!(class_of(layout(9, 1)), Some(1));
        assert_eq!(class_of(layout(4, 64)), Some(3), "alignment can push a request up a class");
        assert_eq!(class_of(layout(2048, 8)), Some(8));
        assert_eq!(class_of(layout(2049, 8)), None);
        assert_eq!(class_of(layout(8, 4096)), None);
    }

    #[test]
    fn freed_blocks_are_reused_lifo() {
        let arena = Arena::new(16 * 1024);
        let mut a = FixedSizeBlockAllocator::new();
        let l = layout(24, 8);
        unsafe {
            a.init(arena.start(), arena.size);
            let p1 = a.alloc(l);
            let p2 = a.alloc(l);
            assert_eq!(p1 as usize % 32, 0, "a 32-byte block is 32-aligned");
            a.dealloc(p1, l);
            a.dealloc(p2, l);
            assert_eq!(a.cached()[2], 2);
            assert_eq!(a.alloc(l), p2, "last freed, first reused");
            assert_eq!(a.alloc(l), p1);
            assert_eq!(a.cached()[2], 0);
        }
    }

    #[test]
    fn large_requests_bypass_the_size_classes() {
        let arena = Arena::new(64 * 1024);
        let mut a = FixedSizeBlockAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            let before = a.fallback_stats().0;
            let p = a.alloc(layout(10_000, 8));
            assert!(!p.is_null());
            a.dealloc(p, layout(10_000, 8));
            assert_eq!(a.fallback_stats().0, before, "returned straight to the fallback");
            assert_eq!(a.cached(), [0; 9]);
        }
    }

    #[test]
    fn stress() {
        let arena = Arena::new(512 * 1024);
        let mut a = FixedSizeBlockAllocator::new();
        unsafe { a.init(arena.start(), arena.size) };
        for seed in 1..4 {
            assert_eq!(run(&mut a, &arena, 5_000, 4096, seed), 0);
        }
    }
}
