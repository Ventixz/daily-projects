//! x86_64 four-level page tables.
//!
//! A virtual address is split into four 9-bit table indices and a 12-bit
//! offset:
//!
//! ```text
//!  63      48 47    39 38    30 29    21 20    12 11         0
//! | sign ext | P4 idx | P3 idx | P2 idx | P1 idx | page offset |
//! ```
//!
//! CR3 holds the physical address of the P4 table. Each table has 512 8-byte
//! entries, and each present entry points at the next table, or, if the
//! `HUGE` bit is set in a P3/P2 entry, directly at a 1 GiB/2 MiB page.
//!
//! The CPU walks the tables using physical addresses, but our code can only
//! dereference virtual ones. Every function here therefore takes a
//! `phys_to_virt` closure that says where a physical frame can be reached.
//! The kernel passes "identity" (the boot code maps the first 1 GiB 1:1); the
//! tests pass a closure into a `Vec` that stands in for RAM.

pub const PAGE_SIZE: u64 = 4096;
pub const ENTRY_COUNT: usize = 512;

pub mod flags {
    pub const PRESENT: u64 = 1 << 0;
    pub const WRITABLE: u64 = 1 << 1;
    pub const USER: u64 = 1 << 2;
    pub const WRITE_THROUGH: u64 = 1 << 3;
    pub const NO_CACHE: u64 = 1 << 4;
    pub const ACCESSED: u64 = 1 << 5;
    pub const DIRTY: u64 = 1 << 6;
    pub const HUGE: u64 = 1 << 7;
    pub const GLOBAL: u64 = 1 << 8;
    pub const NO_EXECUTE: u64 = 1 << 63;
}

/// Bits 12..52 of an entry hold the physical address.
pub const ADDR_MASK: u64 = 0x000f_ffff_ffff_f000;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct Entry(pub u64);

impl Entry {
    pub const fn new(addr: u64, flags: u64) -> Self {
        Entry((addr & ADDR_MASK) | flags)
    }
    pub const fn is_present(self) -> bool {
        self.0 & flags::PRESENT != 0
    }
    pub const fn is_huge(self) -> bool {
        self.0 & flags::HUGE != 0
    }
    pub const fn addr(self) -> u64 {
        self.0 & ADDR_MASK
    }
    pub const fn flags(self) -> u64 {
        self.0 & !ADDR_MASK
    }
}

impl core::fmt::Debug for Entry {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "Entry({:#x}, flags={:#x})", self.addr(), self.flags())
    }
}

#[repr(C, align(4096))]
pub struct PageTable {
    pub entries: [Entry; ENTRY_COUNT],
}

impl PageTable {
    pub const fn empty() -> Self {
        PageTable {
            entries: [Entry(0); ENTRY_COUNT],
        }
    }
}

/// The four table indices of `addr`, P4 first.
pub const fn indices(addr: u64) -> [usize; 4] {
    [
        ((addr >> 39) & 0x1ff) as usize,
        ((addr >> 30) & 0x1ff) as usize,
        ((addr >> 21) & 0x1ff) as usize,
        ((addr >> 12) & 0x1ff) as usize,
    ]
}

/// Bits 48..64 must all equal bit 47; anything else faults.
pub const fn is_canonical(addr: u64) -> bool {
    let top = addr >> 47;
    top == 0 || top == 0x1ffff
}

pub trait FrameAllocator {
    /// Returns the physical address of an unused, 4 KiB-aligned frame.
    fn allocate_frame(&mut self) -> Option<u64>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageSize {
    Size4K,
    Size2M,
    Size1G,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Translation {
    pub phys: u64,
    pub size: PageSize,
    pub flags: u64,
}

/// Walks the tables like the MMU would. Returns `None` for unmapped or
/// non-canonical addresses.
///
/// # Safety
/// `p4` must point to a valid P4 table, and `phys_to_virt` must turn every
/// table address found in it into a valid pointer.
pub unsafe fn translate(p4: *const PageTable, virt: u64, phys_to_virt: impl Fn(u64) -> *mut PageTable) -> Option<Translation> {
    if !is_canonical(virt) {
        return None;
    }
    let idx = indices(virt);
    let mut table = p4;
    for (level, &i) in idx.iter().enumerate() {
        // SAFETY: the caller guarantees the table pointers are valid.
        let entry = unsafe { (*table).entries[i] };
        if !entry.is_present() {
            return None;
        }
        let huge = match level {
            1 if entry.is_huge() => Some((PageSize::Size1G, (1u64 << 30) - 1)),
            2 if entry.is_huge() => Some((PageSize::Size2M, (1u64 << 21) - 1)),
            3 => Some((PageSize::Size4K, PAGE_SIZE - 1)),
            _ => None,
        };
        if let Some((size, offset_mask)) = huge {
            // A huge page's address field must be aligned to its size; the
            // low bits of the address field are reserved (or PAT) there.
            let base = entry.addr() & !offset_mask;
            return Some(Translation {
                phys: base | (virt & offset_mask),
                size,
                flags: entry.flags(),
            });
        }
        table = phys_to_virt(entry.addr());
    }
    unreachable!("the P1 level always returns")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapError {
    NotAligned,
    NotCanonical,
    AlreadyMapped(u64),
    /// An upper level already maps a huge page over this address.
    ParentIsHuge,
    OutOfFrames,
}

/// Maps the 4 KiB page at `virt` to the frame at `phys`, creating any missing
/// intermediate tables with frames from `frames`.
///
/// Intermediate entries get `PRESENT | WRITABLE`, plus `USER` if the leaf has
/// it, because the CPU checks permissions at every level. The caller must
/// flush the TLB entry for `virt` afterwards.
///
/// # Safety
/// As for [`translate`], plus: frames returned by `frames` must be unused and
/// reachable through `phys_to_virt`, and changing the mapping must not break
/// memory the program is still using.
pub unsafe fn map_4k(
    p4: *mut PageTable,
    virt: u64,
    phys: u64,
    leaf_flags: u64,
    frames: &mut impl FrameAllocator,
    phys_to_virt: impl Fn(u64) -> *mut PageTable,
) -> Result<(), MapError> {
    if !virt.is_multiple_of(PAGE_SIZE) || !phys.is_multiple_of(PAGE_SIZE) {
        return Err(MapError::NotAligned);
    }
    if !is_canonical(virt) {
        return Err(MapError::NotCanonical);
    }
    let idx = indices(virt);
    let parent_flags = flags::PRESENT | flags::WRITABLE | (leaf_flags & flags::USER);
    let mut table = p4;
    for &i in &idx[..3] {
        // SAFETY: the caller guarantees the table pointers are valid.
        let entry = unsafe { &mut (*table).entries[i] };
        if entry.is_present() {
            if entry.is_huge() {
                return Err(MapError::ParentIsHuge);
            }
            entry.0 |= parent_flags;
        } else {
            let frame = frames.allocate_frame().ok_or(MapError::OutOfFrames)?;
            // SAFETY: the frame is fresh and reachable, per the contract.
            unsafe { phys_to_virt(frame).write(PageTable::empty()) };
            *entry = Entry::new(frame, parent_flags);
        }
        table = phys_to_virt(entry.addr());
    }
    // SAFETY: as above.
    let leaf = unsafe { &mut (*table).entries[idx[3]] };
    if leaf.is_present() {
        return Err(MapError::AlreadyMapped(leaf.addr()));
    }
    *leaf = Entry::new(phys, leaf_flags | flags::PRESENT);
    Ok(())
}

/// Removes the 4 KiB mapping at `virt` and returns the frame it pointed to.
/// Empty intermediate tables are left in place. The caller must flush the TLB.
///
/// # Safety
/// As for [`map_4k`].
pub unsafe fn unmap_4k(p4: *mut PageTable, virt: u64, phys_to_virt: impl Fn(u64) -> *mut PageTable) -> Option<u64> {
    if !virt.is_multiple_of(PAGE_SIZE) || !is_canonical(virt) {
        return None;
    }
    let idx = indices(virt);
    let mut table = p4;
    for &i in &idx[..3] {
        // SAFETY: caller contract.
        let entry = unsafe { (*table).entries[i] };
        if !entry.is_present() || entry.is_huge() {
            return None;
        }
        table = phys_to_virt(entry.addr());
    }
    // SAFETY: caller contract.
    let leaf = unsafe { &mut (*table).entries[idx[3]] };
    if !leaf.is_present() {
        return None;
    }
    let frame = leaf.addr();
    *leaf = Entry(0);
    Some(frame)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fake physical memory: frame `n` lives at physical address BASE + n*4K.
    struct Ram {
        frames: Vec<PageTable>,
        next: usize,
    }
    const BASE: u64 = 0x20_0000;

    impl Ram {
        fn new(n: usize) -> Self {
            Ram {
                frames: (0..n).map(|_| PageTable::empty()).collect(),
                next: 1,
            } // frame 0 = P4
        }
        fn p4(&mut self) -> *mut PageTable {
            &mut self.frames[0]
        }
        fn phys_to_virt(&mut self) -> impl Fn(u64) -> *mut PageTable + use<> {
            let base_ptr = self.frames.as_mut_ptr();
            move |phys| {
                let n = ((phys - BASE) / PAGE_SIZE) as usize;
                base_ptr.wrapping_add(n)
            }
        }
    }

    struct Frames<'a>(&'a mut usize, usize);
    impl FrameAllocator for Frames<'_> {
        fn allocate_frame(&mut self) -> Option<u64> {
            if *self.0 >= self.1 {
                return None;
            }
            *self.0 += 1;
            Some(BASE + (*self.0 as u64 - 1) * PAGE_SIZE)
        }
    }

    #[test]
    fn splits_addresses_into_indices() {
        assert_eq!(indices(0), [0, 0, 0, 0]);
        assert_eq!(indices(0xb8000), [0, 0, 0, 0xb8]);
        assert_eq!(indices(0x4444_4444_0000), [136, 273, 34, 64]);
        assert_eq!(indices(0xffff_ffff_ffff_f000), [511, 511, 511, 511]);
    }

    #[test]
    fn canonical_means_sign_extended_from_bit_47() {
        assert!(is_canonical(0x0000_7fff_ffff_ffff));
        assert!(is_canonical(0xffff_8000_0000_0000));
        assert!(!is_canonical(0x0000_8000_0000_0000));
        assert!(!is_canonical(0xdead_beef_0000_0000));
    }

    #[test]
    fn map_creates_tables_then_translate_finds_the_frame() {
        let mut ram = Ram::new(16);
        let p4 = ram.p4();
        let ptv = ram.phys_to_virt();
        let mut next = ram.next;
        let virt = 0x4444_4444_0000;
        unsafe {
            map_4k(p4, virt, 0xabc000, flags::WRITABLE, &mut Frames(&mut next, 16), &ptv).unwrap();
        }
        assert_eq!(next, 4, "P3, P2 and P1 tables were allocated");
        let t = unsafe { translate(p4, virt + 0x123, &ptv) }.unwrap();
        assert_eq!(t.phys, 0xabc123);
        assert_eq!(t.size, PageSize::Size4K);
        assert_eq!(t.flags & (flags::PRESENT | flags::WRITABLE), flags::PRESENT | flags::WRITABLE);
        assert_eq!(unsafe { translate(p4, virt + PAGE_SIZE, &ptv) }, None, "the neighbour is unmapped");

        // A second page in the same 2 MiB region reuses all three tables.
        unsafe { map_4k(p4, virt + PAGE_SIZE, 0xabd000, 0, &mut Frames(&mut next, 16), &ptv).unwrap() };
        assert_eq!(next, 4);
    }

    #[test]
    fn mapping_twice_or_misaligned_is_refused() {
        let mut ram = Ram::new(8);
        let p4 = ram.p4();
        let ptv = ram.phys_to_virt();
        let mut next = 1;
        unsafe {
            map_4k(p4, 0x1000, 0x5000, 0, &mut Frames(&mut next, 8), &ptv).unwrap();
            assert_eq!(
                map_4k(p4, 0x1000, 0x6000, 0, &mut Frames(&mut next, 8), &ptv),
                Err(MapError::AlreadyMapped(0x5000))
            );
            assert_eq!(map_4k(p4, 0x1001, 0x6000, 0, &mut Frames(&mut next, 8), &ptv), Err(MapError::NotAligned));
            assert_eq!(
                map_4k(p4, 0x8000_0000_0000, 0x6000, 0, &mut Frames(&mut next, 8), &ptv),
                Err(MapError::NotCanonical)
            );
        }
    }

    #[test]
    fn running_out_of_frames_is_an_error() {
        let mut ram = Ram::new(8);
        let p4 = ram.p4();
        let ptv = ram.phys_to_virt();
        let mut next = 1;
        let r = unsafe { map_4k(p4, 0x1000, 0x5000, 0, &mut Frames(&mut next, 3), &ptv) };
        assert_eq!(r, Err(MapError::OutOfFrames));
    }

    #[test]
    fn translate_understands_huge_pages() {
        let mut ram = Ram::new(8);
        let p4 = ram.p4();
        let ptv = ram.phys_to_virt();
        // P4[0] -> P3 (frame 1); P3[0] -> P2 (frame 2); P2[1] = 2 MiB page at 0x4000_0000.
        // P3[1] = 1 GiB page at 0x8000_0000.
        ram.frames[0].entries[0] = Entry::new(BASE + PAGE_SIZE, flags::PRESENT | flags::WRITABLE);
        ram.frames[1].entries[0] = Entry::new(BASE + 2 * PAGE_SIZE, flags::PRESENT | flags::WRITABLE);
        ram.frames[2].entries[1] = Entry::new(0x4000_0000, flags::PRESENT | flags::HUGE);
        ram.frames[1].entries[1] = Entry::new(0x8000_0000, flags::PRESENT | flags::HUGE);
        unsafe {
            let t = translate(p4, 0x20_0000 + 0x1_2345, &ptv).unwrap();
            assert_eq!((t.phys, t.size), (0x4001_2345, PageSize::Size2M));
            let t = translate(p4, 0x4000_0000 + 0x123_4567, &ptv).unwrap();
            assert_eq!((t.phys, t.size), (0x8123_4567, PageSize::Size1G));
            assert_eq!(map_4k(p4, 0x20_0000, 0x1000, 0, &mut Frames(&mut 3, 8), &ptv), Err(MapError::ParentIsHuge));
        }
    }

    #[test]
    fn user_bit_propagates_to_parent_tables() {
        let mut ram = Ram::new(8);
        let p4 = ram.p4();
        let ptv = ram.phys_to_virt();
        unsafe { map_4k(p4, 0x40_0000, 0x7000, flags::USER, &mut Frames(&mut 1, 8), &ptv).unwrap() };
        assert_ne!(ram.frames[0].entries[0].flags() & flags::USER, 0);
    }

    #[test]
    fn unmap_returns_the_frame_and_clears_the_entry() {
        let mut ram = Ram::new(8);
        let p4 = ram.p4();
        let ptv = ram.phys_to_virt();
        unsafe {
            map_4k(p4, 0x3000, 0x9000, flags::WRITABLE, &mut Frames(&mut 1, 8), &ptv).unwrap();
            assert_eq!(unmap_4k(p4, 0x3000, &ptv), Some(0x9000));
            assert_eq!(unmap_4k(p4, 0x3000, &ptv), None);
            assert_eq!(translate(p4, 0x3000, &ptv), None);
        }
    }
}
