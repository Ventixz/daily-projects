//! Turning the Multiboot information into what the memory manager needs:
//! a list of usable RAM regions and a list of ranges it must not touch.

use kcore::frames::Region;
use kcore::multiboot::{self, INFO_SIZE, RegionKind};
use kcore::spin::Mutex;

pub const MAX: usize = 32;

pub struct BootData {
    pub usable: [Region; MAX],
    pub usable_len: usize,
    pub reserved: [Region; MAX],
    pub reserved_len: usize,
    pub mem_kib: Option<(u32, u32)>,
}

impl BootData {
    pub fn usable(&self) -> &[Region] {
        &self.usable[..self.usable_len]
    }
    pub fn reserved(&self) -> &[Region] {
        &self.reserved[..self.reserved_len]
    }
    fn reserve(&mut self, start: u64, end: u64) {
        if self.reserved_len < MAX {
            self.reserved[self.reserved_len] = Region::new(start, end);
            self.reserved_len += 1;
        }
    }
    fn add_usable(&mut self, start: u64, end: u64) {
        if self.usable_len < MAX {
            self.usable[self.usable_len] = Region::new(start, end);
            self.usable_len += 1;
        }
    }
}

unsafe extern "C" {
    static __kernel_start: u8;
    static __kernel_end: u8;
}

pub fn kernel_image() -> (u64, u64) {
    (&raw const __kernel_start as u64, &raw const __kernel_end as u64)
}

/// A copy of the command line QEMU passed (`<kernel path> <-append text>`).
#[derive(Clone, Copy)]
pub struct Cmdline {
    buf: [u8; 256],
    len: usize,
}

impl Cmdline {
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.buf[..self.len]).unwrap_or("")
    }
}

static CMDLINE: Mutex<Cmdline> = Mutex::new(Cmdline { buf: [0; 256], len: 0 });

pub fn cmdline() -> Cmdline {
    *CMDLINE.lock()
}

/// Reads the Multiboot info at physical address `info_addr`. The boot code
/// identity-maps the first 1 GiB, where QEMU puts it, so the physical address
/// is also a valid pointer.
pub fn read(info_addr: u32) -> BootData {
    let mut data = BootData {
        usable: [Region::default(); MAX],
        usable_len: 0,
        reserved: [Region::default(); MAX],
        reserved_len: 0,
        mem_kib: None,
    };
    let info_addr = info_addr as u64;
    let bytes = unsafe { &*(info_addr as *const [u8; INFO_SIZE]) };
    let info = multiboot::parse_info(bytes);
    data.mem_kib = info.mem;

    let (kstart, kend) = kernel_image();
    data.reserve(0, 0x10_0000); // real-mode IVT, BIOS data, VGA memory, ROMs
    data.reserve(kstart, kend);
    data.reserve(info_addr, info_addr + INFO_SIZE as u64);

    if let Some(addr) = info.cmdline_addr {
        let src = addr as u64 as *const u8;
        let mut copy = Cmdline { buf: [0; 256], len: 0 };
        // Read the NUL-terminated string, keeping at most 256 bytes.
        let mut len = 0;
        while let byte @ 1..=255 = unsafe { *src.add(len) } {
            if len < copy.buf.len() {
                copy.buf[len] = byte;
                copy.len = len + 1;
            }
            len += 1;
        }
        *CMDLINE.lock() = copy;
        data.reserve(addr as u64, addr as u64 + len as u64 + 1);
    }

    if let Some((addr, len)) = info.mmap {
        let map = unsafe { core::slice::from_raw_parts(addr as u64 as *const u8, len as usize) };
        for e in multiboot::memory_map(map) {
            if e.kind == RegionKind::Usable {
                data.add_usable(e.base, e.base.saturating_add(e.len));
            }
        }
        data.reserve(addr as u64, addr as u64 + len as u64);
    } else if let Some((_, upper_kib)) = info.mem {
        // No map: trust "memory above 1 MiB" as one region.
        data.add_usable(0x10_0000, 0x10_0000 + upper_kib as u64 * 1024);
    }
    data
}
