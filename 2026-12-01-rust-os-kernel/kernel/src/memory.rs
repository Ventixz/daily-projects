//! Physical frames and the kernel's own page mappings.
//!
//! The boot code left us with the first 1 GiB identity-mapped by 2 MiB
//! pages. That is enough to reach every page table we create, as long as the
//! frames for them come from below 1 GiB, so `phys_to_virt` is the identity
//! function. On top of it the kernel maps, with 4 KiB pages:
//!
//! * its stack at `STACK_BOTTOM`, with an unmapped guard page below it, so an
//!   overflow page-faults instead of silently overwriting whatever is below;
//! * the heap at `HEAP_START`.
//!
//! Both addresses sit far outside the identity map, so mapping them makes the
//! code build fresh P3, P2 and P1 tables.

use kcore::frames::BootFrameAllocator;
use kcore::paging::{self, ADDR_MASK, FrameAllocator, MapError, PAGE_SIZE, PageTable, Translation, flags};
use kcore::spin::Mutex;

use crate::bootinfo::BootData;
use crate::cpu::{invlpg, read_cr3, without_interrupts};

/// Physical memory the kernel can reach through the identity map.
pub const PHYS_LIMIT: u64 = 1 << 30;

pub const STACK_GUARD: u64 = 0x5555_5555_0000;
pub const STACK_PAGES: u64 = 16;
pub const STACK_BOTTOM: u64 = STACK_GUARD + PAGE_SIZE;
pub const STACK_TOP: u64 = STACK_BOTTOM + STACK_PAGES * PAGE_SIZE;

pub const HEAP_START: u64 = 0x4444_4444_0000;
pub const HEAP_SIZE: u64 = 1024 * 1024;

static FRAMES: Mutex<Option<BootFrameAllocator>> = Mutex::new(None);

fn phys_to_virt(phys: u64) -> *mut PageTable {
    assert!(phys < PHYS_LIMIT, "page table at {phys:#x} is outside the identity map");
    phys as *mut PageTable
}

fn active_p4() -> *mut PageTable {
    phys_to_virt(read_cr3() & ADDR_MASK)
}

struct Global;
impl FrameAllocator for Global {
    fn allocate_frame(&mut self) -> Option<u64> {
        allocate_frame()
    }
}

pub fn init(boot: &BootData) {
    let allocator = BootFrameAllocator::new(boot.usable(), boot.reserved(), PHYS_LIMIT);
    without_interrupts(|| *FRAMES.lock() = Some(allocator));
}

pub fn allocate_frame() -> Option<u64> {
    without_interrupts(|| FRAMES.lock().as_mut().expect("memory::init not called").allocate_frame())
}

/// (frames handed out, frames still free)
pub fn frame_stats() -> (usize, usize) {
    without_interrupts(|| FRAMES.lock().as_ref().map_or((0, 0), |f| (f.allocated(), f.remaining())))
}

pub fn translate(virt: u64) -> Option<Translation> {
    unsafe { paging::translate(active_p4(), virt, phys_to_virt) }
}

/// Maps the page at `virt` to `frame`. `map_4k` refuses to overwrite a
/// present entry, and CPUs never cache "not present" in the TLB, so a new
/// mapping needs no flush. Removing or changing one does: see [`unmap`].
pub fn map_to(virt: u64, frame: u64, leaf_flags: u64) -> Result<(), MapError> {
    unsafe { paging::map_4k(active_p4(), virt, frame, leaf_flags, &mut Global, phys_to_virt) }
}

/// Maps `pages` fresh frames at `start`.
pub fn map_range(start: u64, pages: u64, leaf_flags: u64) -> Result<(), MapError> {
    for i in 0..pages {
        let frame = allocate_frame().ok_or(MapError::OutOfFrames)?;
        map_to(start + i * PAGE_SIZE, frame, leaf_flags)?;
    }
    Ok(())
}

/// Unmaps one page and returns its frame (which this simple kernel then leaks).
pub fn unmap(virt: u64) -> Option<u64> {
    let frame = unsafe { paging::unmap_4k(active_p4(), virt, phys_to_virt) };
    // Without this the CPU keeps using its cached translation (the TLB
    // entry) and the old frame stays reachable through `virt`.
    invlpg(virt);
    frame
}

pub fn map_kernel_stack() {
    map_range(STACK_BOTTOM, STACK_PAGES, flags::WRITABLE).expect("mapping the kernel stack");
    assert!(translate(STACK_GUARD).is_none(), "the guard page must stay unmapped");
}

pub fn map_heap() {
    map_range(HEAP_START, HEAP_SIZE / PAGE_SIZE, flags::WRITABLE).expect("mapping the heap");
}
