//! The kernel's `#[global_allocator]`: the fixed-size-block allocator from
//! kcore over the heap pages that `memory::map_heap` mapped.
//!
//! The lock is taken with interrupts disabled. Otherwise an interrupt that
//! arrives while the heap is locked, and whose handler drops the last
//! reference to something on the heap, would spin forever on that lock.

use core::alloc::{GlobalAlloc, Layout};

use kcore::heap::RawAlloc;
use kcore::heap::fixed_block::{BLOCK_SIZES, FixedSizeBlockAllocator};
use kcore::spin::Mutex;

use crate::cpu::without_interrupts;
use crate::memory::{HEAP_SIZE, HEAP_START};

pub struct KernelHeap(Mutex<FixedSizeBlockAllocator>);

unsafe impl GlobalAlloc for KernelHeap {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        without_interrupts(|| unsafe { self.0.lock().alloc(layout) })
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        without_interrupts(|| unsafe { self.0.lock().dealloc(ptr, layout) })
    }
}

#[global_allocator]
static ALLOCATOR: KernelHeap = KernelHeap(Mutex::new(FixedSizeBlockAllocator::new()));

pub fn init() {
    crate::memory::map_heap();
    without_interrupts(|| unsafe { ALLOCATOR.0.lock().init(HEAP_START as usize, HEAP_SIZE as usize) });
}

pub struct HeapStats {
    pub fallback_free: usize,
    pub fallback_regions: usize,
    pub cached: [usize; BLOCK_SIZES.len()],
}

pub fn stats() -> HeapStats {
    without_interrupts(|| {
        let a = ALLOCATOR.0.lock();
        let (free, regions) = a.fallback_stats();
        HeapStats {
            fallback_free: free,
            fallback_regions: regions,
            cached: a.cached(),
        }
    })
}
