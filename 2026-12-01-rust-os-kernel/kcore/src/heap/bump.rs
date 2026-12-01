use core::alloc::Layout;
use core::ptr;

use super::{RawAlloc, align_up};

pub struct BumpAllocator {
    heap_start: usize,
    heap_end: usize,
    next: usize,
    allocations: usize,
}

impl Default for BumpAllocator {
    fn default() -> Self {
        Self::new()
    }
}

impl BumpAllocator {
    pub const fn new() -> Self {
        BumpAllocator {
            heap_start: 0,
            heap_end: 0,
            next: 0,
            allocations: 0,
        }
    }

    /// # Safety
    /// `[start, start + size)` must be unused, writable memory.
    pub unsafe fn init(&mut self, start: usize, size: usize) {
        self.heap_start = start;
        self.heap_end = start + size;
        self.next = start;
    }

    pub fn used(&self) -> usize {
        self.next - self.heap_start
    }
}

impl RawAlloc for BumpAllocator {
    unsafe fn alloc(&mut self, layout: Layout) -> *mut u8 {
        let Some(start) = align_up(self.next, layout.align()) else {
            return ptr::null_mut();
        };
        let Some(end) = start.checked_add(layout.size()) else {
            return ptr::null_mut();
        };
        if end > self.heap_end {
            return ptr::null_mut();
        }
        self.next = end;
        self.allocations += 1;
        start as *mut u8
    }

    unsafe fn dealloc(&mut self, _ptr: *mut u8, _layout: Layout) {
        self.allocations -= 1;
        if self.allocations == 0 {
            self.next = self.heap_start;
        }
    }
}

// SAFETY: the allocator only stores addresses; it doesn't share them.
unsafe impl Send for BumpAllocator {}

#[cfg(test)]
mod tests {
    use super::super::stress::{Arena, run};
    use super::*;

    #[test]
    fn allocations_are_consecutive_and_aligned() {
        let arena = Arena::new(4096);
        let mut a = BumpAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            let p1 = a.alloc(Layout::from_size_align(3, 1).unwrap()) as usize;
            let p2 = a.alloc(Layout::from_size_align(8, 8).unwrap()) as usize;
            assert_eq!(p1, arena.start());
            assert_eq!(p2, arena.start() + 8, "padded up to the 8-byte boundary");
        }
    }

    #[test]
    fn memory_is_reused_only_when_everything_is_freed() {
        let arena = Arena::new(4096);
        let mut a = BumpAllocator::new();
        let l = Layout::from_size_align(1024, 8).unwrap();
        unsafe {
            a.init(arena.start(), arena.size);
            let ps: Vec<_> = (0..4).map(|_| a.alloc(l)).collect();
            assert!(a.alloc(l).is_null(), "heap is full");
            for &p in &ps[..3] {
                a.dealloc(p, l);
            }
            assert!(a.alloc(l).is_null(), "one block is still live, so nothing is reclaimed");
            a.dealloc(ps[3], l);
            assert_eq!(a.used(), 0);
            assert_eq!(a.alloc(l) as usize, arena.start());
        }
    }

    #[test]
    fn huge_requests_fail_instead_of_overflowing() {
        let arena = Arena::new(4096);
        let mut a = BumpAllocator::new();
        unsafe {
            a.init(arena.start(), arena.size);
            assert!(a.alloc(Layout::from_size_align(isize::MAX as usize, 1).unwrap()).is_null());
        }
    }

    #[test]
    fn stress() {
        let arena = Arena::new(1 << 20);
        let mut a = BumpAllocator::new();
        unsafe { a.init(arena.start(), arena.size) };
        run(&mut a, &arena, 2_000, 256, 7);
        assert_eq!(a.used(), 0, "everything was freed, so the bump pointer reset");
    }
}
