//! Handing out physical memory one 4 KiB frame at a time.
//!
//! This runs before there is a heap, so it can't use `Vec`: it copies the
//! usable regions into a fixed array and walks them with a cursor. Frames
//! that overlap a reserved range (the kernel image, the boot info, low
//! memory) are skipped. Frames are never returned; the kernel only needs
//! them for page tables, the heap and its stack, which live forever.

use crate::paging::{FrameAllocator, PAGE_SIZE};

pub const MAX_REGIONS: usize = 32;

/// A half-open physical range `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Region {
    pub start: u64,
    pub end: u64,
}

impl Region {
    pub const fn new(start: u64, end: u64) -> Self {
        Region { start, end }
    }

    fn overlaps(&self, start: u64, end: u64) -> bool {
        self.start < end && start < self.end
    }
}

pub struct BootFrameAllocator {
    usable: [Region; MAX_REGIONS],
    usable_len: usize,
    reserved: [Region; MAX_REGIONS],
    reserved_len: usize,
    region: usize,
    next: u64,
    allocated: usize,
}

const fn align_up(x: u64) -> u64 {
    (x + PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}

const fn align_down(x: u64) -> u64 {
    x & !(PAGE_SIZE - 1)
}

impl BootFrameAllocator {
    /// `limit` caps physical addresses: the kernel can only reach memory its
    /// page tables map, and the boot code identity-maps the first 1 GiB.
    /// Regions beyond `MAX_REGIONS` are ignored.
    pub fn new(usable: &[Region], reserved: &[Region], limit: u64) -> Self {
        let mut a = BootFrameAllocator {
            usable: [Region::default(); MAX_REGIONS],
            usable_len: 0,
            reserved: [Region::default(); MAX_REGIONS],
            reserved_len: 0,
            region: 0,
            next: 0,
            allocated: 0,
        };
        for r in usable {
            let start = align_up(r.start);
            let end = align_down(r.end.min(limit));
            if start < end && a.usable_len < MAX_REGIONS {
                a.usable[a.usable_len] = Region::new(start, end);
                a.usable_len += 1;
            }
        }
        for r in reserved.iter().take(MAX_REGIONS) {
            a.reserved[a.reserved_len] = *r;
            a.reserved_len += 1;
        }
        a.next = a.usable.first().map_or(0, |r| r.start);
        a
    }

    pub fn allocated(&self) -> usize {
        self.allocated
    }

    /// Frames not yet handed out (reserved frames excluded).
    pub fn remaining(&self) -> usize {
        let mut count = 0;
        let mut region = self.region;
        let mut next = self.next;
        while region < self.usable_len {
            let r = self.usable[region];
            let mut addr = next.max(r.start);
            while addr < r.end {
                if !self.is_reserved(addr) {
                    count += 1;
                }
                addr += PAGE_SIZE;
            }
            region += 1;
            next = 0;
        }
        count
    }

    fn is_reserved(&self, frame: u64) -> bool {
        self.reserved[..self.reserved_len].iter().any(|r| r.overlaps(frame, frame + PAGE_SIZE))
    }
}

impl FrameAllocator for BootFrameAllocator {
    fn allocate_frame(&mut self) -> Option<u64> {
        while self.region < self.usable_len {
            let r = self.usable[self.region];
            if self.next < r.start {
                self.next = r.start;
            }
            while self.next < r.end {
                let frame = self.next;
                self.next += PAGE_SIZE;
                if !self.is_reserved(frame) {
                    self.allocated += 1;
                    return Some(frame);
                }
            }
            self.region += 1;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drain(a: &mut BootFrameAllocator) -> Vec<u64> {
        std::iter::from_fn(|| a.allocate_frame()).collect()
    }

    #[test]
    fn hands_out_aligned_frames_from_each_region_in_turn() {
        let mut a = BootFrameAllocator::new(&[Region::new(0x1000, 0x3000), Region::new(0x10_0800, 0x10_3000)], &[], u64::MAX);
        assert_eq!(a.remaining(), 4);
        assert_eq!(drain(&mut a), vec![0x1000, 0x2000, 0x10_1000, 0x10_2000]);
        assert_eq!(a.allocated(), 4);
        assert_eq!(a.remaining(), 0);
    }

    #[test]
    fn skips_frames_touching_reserved_ranges() {
        // Kernel image at 1 MiB..1 MiB+0x1801 covers two frames partially or fully.
        let mut a = BootFrameAllocator::new(&[Region::new(0x10_0000, 0x10_5000)], &[Region::new(0x10_0000, 0x10_1801)], u64::MAX);
        assert_eq!(a.remaining(), 3);
        assert_eq!(drain(&mut a), vec![0x10_2000, 0x10_3000, 0x10_4000]);
    }

    #[test]
    fn limit_cuts_off_unreachable_memory() {
        let mut a = BootFrameAllocator::new(&[Region::new(0x3000, 0x8000), Region::new(0x9000, 0xa000)], &[], 0x5000);
        assert_eq!(drain(&mut a), vec![0x3000, 0x4000]);
    }

    #[test]
    fn empty_or_tiny_regions_yield_nothing() {
        let mut a = BootFrameAllocator::new(&[Region::new(0x1001, 0x1fff)], &[], u64::MAX);
        assert_eq!(a.allocate_frame(), None);
        let mut b = BootFrameAllocator::new(&[], &[], u64::MAX);
        assert_eq!(b.allocate_frame(), None);
    }
}
