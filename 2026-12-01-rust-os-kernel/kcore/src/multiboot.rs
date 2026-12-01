//! Reading the Multiboot (version 1) information structure.
//!
//! QEMU's `-kernel` option implements the Multiboot spec: it loads our ELF,
//! puts a magic number in EAX and the physical address of an information
//! structure in EBX, and jumps to the entry point in 32-bit protected mode.
//! The structure tells us how much RAM there is, where it is (the memory map)
//! and what command line was passed with `-append`.
//!
//! These functions take byte slices so they can be tested without a real
//! bootloader. The kernel builds the slices from the physical addresses.

/// What the bootloader leaves in EAX.
pub const BOOTLOADER_MAGIC: u32 = 0x2bad_b002;
/// Bytes of the info structure we read (up to and including the
/// boot-loader-name field).
pub const INFO_SIZE: usize = 68;

const FLAG_MEM: u32 = 1 << 0;
const FLAG_CMDLINE: u32 = 1 << 2;
const FLAG_MMAP: u32 = 1 << 6;
const FLAG_LOADER_NAME: u32 = 1 << 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BootInfo {
    pub flags: u32,
    /// KiB of memory below 1 MiB, and KiB above 1 MiB up to the first hole.
    pub mem: Option<(u32, u32)>,
    pub cmdline_addr: Option<u32>,
    /// Physical address and length in bytes of the memory map.
    pub mmap: Option<(u32, u32)>,
    pub loader_name_addr: Option<u32>,
}

fn u32_at(bytes: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], off: usize) -> u64 {
    u64::from_le_bytes(bytes[off..off + 8].try_into().unwrap())
}

pub fn parse_info(bytes: &[u8; INFO_SIZE]) -> BootInfo {
    let flags = u32_at(bytes, 0);
    let has = |bit: u32| flags & bit != 0;
    BootInfo {
        flags,
        mem: has(FLAG_MEM).then(|| (u32_at(bytes, 4), u32_at(bytes, 8))),
        cmdline_addr: has(FLAG_CMDLINE).then(|| u32_at(bytes, 16)),
        mmap: has(FLAG_MMAP).then(|| (u32_at(bytes, 48), u32_at(bytes, 44))),
        loader_name_addr: has(FLAG_LOADER_NAME).then(|| u32_at(bytes, 64)),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    Usable,
    Reserved,
    AcpiReclaimable,
    AcpiNvs,
    BadMemory,
    Other(u32),
}

impl RegionKind {
    fn from_raw(raw: u32) -> Self {
        match raw {
            1 => RegionKind::Usable,
            2 => RegionKind::Reserved,
            3 => RegionKind::AcpiReclaimable,
            4 => RegionKind::AcpiNvs,
            5 => RegionKind::BadMemory,
            other => RegionKind::Other(other),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MmapEntry {
    pub base: u64,
    pub len: u64,
    pub kind: RegionKind,
}

/// Iterates over memory map entries. Each entry starts with its own size
/// (not counting the size field), so the stride is `size + 4`, which lets
/// future bootloaders append fields.
pub struct MmapIter<'a> {
    bytes: &'a [u8],
    offset: usize,
}

pub fn memory_map(bytes: &[u8]) -> MmapIter<'_> {
    MmapIter { bytes, offset: 0 }
}

impl Iterator for MmapIter<'_> {
    type Item = MmapEntry;

    fn next(&mut self) -> Option<MmapEntry> {
        let rest = self.bytes.get(self.offset..)?;
        if rest.len() < 24 {
            return None;
        }
        let size = u32_at(rest, 0) as usize;
        if size < 20 {
            // Malformed: stop rather than loop forever or misread.
            self.offset = self.bytes.len();
            return None;
        }
        let entry = MmapEntry {
            base: u64_at(rest, 4),
            len: u64_at(rest, 12),
            kind: RegionKind::from_raw(u32_at(rest, 20)),
        };
        self.offset += size + 4;
        Some(entry)
    }
}

/// Finds `key=value` in a space-separated command line.
pub fn cmdline_value<'a>(cmdline: &'a str, key: &str) -> Option<&'a str> {
    cmdline.split_ascii_whitespace().find_map(|arg| arg.strip_prefix(key)?.strip_prefix('='))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(base: u64, len: u64, kind: u32) -> Vec<u8> {
        let mut v = 20u32.to_le_bytes().to_vec();
        v.extend(base.to_le_bytes());
        v.extend(len.to_le_bytes());
        v.extend(kind.to_le_bytes());
        v
    }

    #[test]
    fn parses_only_fields_whose_flag_is_set() {
        let mut info = [0u8; INFO_SIZE];
        info[0..4].copy_from_slice(&(FLAG_MEM | FLAG_MMAP).to_le_bytes());
        info[4..8].copy_from_slice(&639u32.to_le_bytes());
        info[8..12].copy_from_slice(&129_920u32.to_le_bytes());
        info[16..20].copy_from_slice(&0x1234u32.to_le_bytes()); // cmdline, but flag clear
        info[44..48].copy_from_slice(&48u32.to_le_bytes());
        info[48..52].copy_from_slice(&0x9000u32.to_le_bytes());
        let parsed = parse_info(&info);
        assert_eq!(parsed.mem, Some((639, 129_920)));
        assert_eq!(parsed.mmap, Some((0x9000, 48)));
        assert_eq!(parsed.cmdline_addr, None);
        assert_eq!(parsed.loader_name_addr, None);
    }

    #[test]
    fn walks_a_qemu_style_memory_map() {
        let mut bytes = entry(0, 0x9fc00, 1);
        bytes.extend(entry(0x9fc00, 0x400, 2));
        bytes.extend(entry(0x100000, 0x7ee0000, 1));
        bytes.extend(entry(0xfffc0000, 0x40000, 2));
        let entries: Vec<_> = memory_map(&bytes).collect();
        assert_eq!(entries.len(), 4);
        assert_eq!(
            entries[2],
            MmapEntry {
                base: 0x100000,
                len: 0x7ee0000,
                kind: RegionKind::Usable
            }
        );
        assert_eq!(entries[3].kind, RegionKind::Reserved);
    }

    #[test]
    fn honours_larger_entry_sizes() {
        let mut bytes = 28u32.to_le_bytes().to_vec(); // 8 extra bytes per entry
        bytes.extend(0x1000u64.to_le_bytes());
        bytes.extend(0x2000u64.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend([0xaa; 8]);
        bytes.extend(entry(0x5000, 0x1000, 7));
        let entries: Vec<_> = memory_map(&bytes).collect();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[1].kind, RegionKind::Other(7));
    }

    #[test]
    fn stops_on_truncated_or_malformed_entries() {
        let bytes = entry(0, 0x1000, 1);
        assert_eq!(memory_map(&bytes[..20]).count(), 0);
        let mut bad = 4u32.to_le_bytes().to_vec();
        bad.extend([0u8; 40]);
        assert_eq!(memory_map(&bad).count(), 0);
    }

    #[test]
    fn finds_command_line_values() {
        let cmd = "/path/to/kernel.elf  test=stack_overflow verbose";
        assert_eq!(cmdline_value(cmd, "test"), Some("stack_overflow"));
        assert_eq!(cmdline_value(cmd, "verbose"), None, "a bare flag has no value");
        assert_eq!(cmdline_value(cmd, "tes"), None, "keys must match exactly");
        assert_eq!(cmdline_value("", "test"), None);
    }
}
