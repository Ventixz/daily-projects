//! A first-fit allocator over an address-ordered free list.
//!
//! Free regions store their own bookkeeping: the first 16 bytes of each free
//! region are a [`Node`] holding its size and a pointer to the next free
//! region. So the list costs no memory of its own, but no block can be
//! smaller than a `Node`.
//!
//! Keeping the list sorted by address makes merging cheap: on free, the new
//! region can only touch the node just before it and the node just after it.
//! Without merging, freeing two adjacent 8 KiB blocks would leave two 8 KiB
//! holes that a 16 KiB request can't use.

use core::alloc::Layout;
use core::mem::{align_of, size_of};
use core::ptr;

use super::{RawAlloc, align_up};

struct Node {
    size: usize,
    next: *mut Node,
}

const MIN_BLOCK: usize = size_of::<Node>();

pub struct LinkedListAllocator {
    head: *mut Node,
}

// SAFETY: the free list is only reachable through `&mut self`.
unsafe impl Send for LinkedListAllocator {}

impl Default for LinkedListAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl LinkedListAllocator {
    pub const fn new() -> Self {
        LinkedListAllocator { head: ptr::null_mut() }
    }

    /// # Safety
    /// `[start, start + size)` must be unused, writable memory, and `init`
    /// may only add each range once.
    pub unsafe fn init(&mut self, start: usize, size: usize) {
        let aligned = align_up(start, align_of::<Node>()).expect("heap start overflows");
        let size = size.saturating_sub(aligned - start) & !(align_of::<Node>() - 1);
        if size >= MIN_BLOCK {
            unsafe { self.add_free_region(aligned, size) };
        }
    }

    /// Total free bytes and number of free regions.
    pub fn stats(&self) -> (usize, usize) {
        let (mut bytes, mut regions) = (0, 0);
        let mut cur = self.head;
        while !cur.is_null() {
            // SAFETY: list nodes are valid while they are in the list.
            unsafe {
                bytes += (*cur).size;
                cur = (*cur).next;
            }
            regions += 1;
        }
        (bytes, regions)
    }

    /// Inserts a free region in address order and merges it with its
    /// neighbours if they touch.
    unsafe fn add_free_region(&mut self, addr: usize, size: usize) {
        debug_assert_eq!(addr % align_of::<Node>(), 0);
        debug_assert!(size >= MIN_BLOCK);
        unsafe {
            let mut prev: *mut Node = ptr::null_mut();
            let mut next = self.head;
            while !next.is_null() && (next as usize) < addr {
                prev = next;
                next = (*next).next;
            }
            let node = addr as *mut Node;
            node.write(Node { size, next });
            if prev.is_null() {
                self.head = node;
            } else {
                (*prev).next = node;
            }
            if !next.is_null() && addr + size == next as usize {
                (*node).size += (*next).size;
                (*node).next = (*next).next;
            }
            if !prev.is_null() && prev as usize + (*prev).size == addr {
                (*prev).size += (*node).size;
                (*prev).next = (*node).next;
            }
        }
    }

    /// Rounds a request up so that every block can later hold a `Node` and
    /// leaves the next free region suitably aligned.
    fn size_align(layout: Layout) -> (usize, usize) {
        let layout = layout.align_to(align_of::<Node>()).expect("alignment overflow").pad_to_align();
        (layout.size().max(MIN_BLOCK), layout.align())
    }

    /// Where a block could go inside a free region, if it fits. Leftovers in
    /// front and behind must each be either empty or big enough to become
    /// free regions themselves.
    fn fit(region: usize, region_size: usize, size: usize, align: usize) -> Option<usize> {
        let region_end = region + region_size;
        let mut start = align_up(region, align)?;
        if start != region && start - region < MIN_BLOCK {
            start = align_up(region + MIN_BLOCK, align)?;
        }
        let end = start.checked_add(size)?;
        if end > region_end {
            return None;
        }
        let back = region_end - end;
        if back != 0 && back < MIN_BLOCK {
            return None;
        }
        Some(start)
    }
}

impl RawAlloc for LinkedListAllocator {
    unsafe fn alloc(&mut self, layout: Layout) -> *mut u8 {
        let (size, align) = Self::size_align(layout);
        unsafe {
            let mut prev: *mut Node = ptr::null_mut();
            let mut cur = self.head;
            while !cur.is_null() {
                let region = cur as usize;
                let region_size = (*cur).size;
                if let Some(start) = Self::fit(region, region_size, size, align) {
                    let next = (*cur).next;
                    if prev.is_null() {
                        self.head = next;
                    } else {
                        (*prev).next = next;
                    }
                    if start > region {
                        self.add_free_region(region, start - region);
                    }
                    let end = start + size;
                    if end < region + region_size {
                        self.add_free_region(end, region + region_size - end);
                    }
                    return start as *mut u8;
                }
                prev = cur;
                cur = (*cur).next;
            }
        }
        ptr::null_mut()
    }

    unsafe fn dealloc(&mut self, ptr: *mut u8, layout: Layout) {
        let (size, _) = Self::size_align(layout);
        unsafe { self.add_free_region(ptr as usize, size) }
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
    fn first_fit_from_the_lowest_address() {
        let arena = Arena::new(4096);
        let mut a = LinkedListAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            let p = a.alloc(layout(100, 8));
            assert_eq!(p as usize, arena.start());
            assert_eq!(a.stats(), (4096 - 104, 1));
        }
    }

    #[test]
    fn freeing_neighbours_merges_them_back_into_one_region() {
        let arena = Arena::new(4096);
        let mut a = LinkedListAllocator::new();
        let l = layout(1024, 8);
        unsafe {
            a.init(arena.start(), arena.size);
            let ps: Vec<_> = (0..4).map(|_| a.alloc(l)).collect();
            assert_eq!(a.stats(), (0, 0));
            // Free out of order: 1 and 3 leave two holes, then 2 bridges them,
            // then 0 joins the front.
            a.dealloc(ps[1], l);
            a.dealloc(ps[3], l);
            assert_eq!(a.stats(), (2048, 2));
            a.dealloc(ps[2], l);
            assert_eq!(a.stats(), (3072, 1));
            a.dealloc(ps[0], l);
            assert_eq!(a.stats(), (4096, 1));
            // The whole heap is one block again.
            assert_eq!(a.alloc(layout(4096, 8)) as usize, arena.start());
        }
    }

    #[test]
    fn alignment_padding_becomes_a_free_region() {
        let arena = Arena::new(8192);
        let mut a = LinkedListAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            let small = a.alloc(layout(16, 8));
            let big = a.alloc(layout(64, 1024));
            assert_eq!(big as usize % 1024, 0);
            assert_eq!(big as usize, arena.start() + 1024);
            // [16 used][1008 free][64 used][rest free]
            assert_eq!(a.stats().1, 2);
            a.dealloc(small, layout(16, 8));
            a.dealloc(big, layout(64, 1024));
            assert_eq!(a.stats(), (8192, 1));
        }
    }

    #[test]
    fn tiny_requests_still_reserve_room_for_a_node() {
        let arena = Arena::new(4096);
        let mut a = LinkedListAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            let p1 = a.alloc(layout(1, 1)) as usize;
            let p2 = a.alloc(layout(1, 1)) as usize;
            assert_eq!(p2 - p1, MIN_BLOCK);
        }
    }

    #[test]
    fn exhaustion_returns_null() {
        let arena = Arena::new(4096);
        let mut a = LinkedListAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            assert!(a.alloc(layout(4097, 8)).is_null());
            assert!(!a.alloc(layout(4096, 8)).is_null());
            assert!(a.alloc(layout(1, 1)).is_null());
        }
    }

    #[test]
    fn unaligned_init_is_trimmed() {
        let arena = Arena::new(4096);
        let mut a = LinkedListAllocator::new();
        unsafe { a.init(arena.start() + 3, 100) };
        // start+3 rounds up to start+8; the 95 bytes left round down to 88.
        assert_eq!(a.stats(), (88, 1));
    }

    #[test]
    fn stress_returns_to_one_region() {
        let arena = Arena::new(256 * 1024);
        let mut a = LinkedListAllocator::new();
        unsafe { a.init(arena.start(), arena.size) };
        for seed in 1..6 {
            let failures = run(&mut a, &arena, 5_000, 2048, seed);
            assert_eq!(failures, 0);
            assert_eq!(a.stats(), (arena.size, 1), "all frees merged back together (seed {seed})");
        }
    }
}
