//! Repackaging the 64-bit kernel ELF as a 32-bit ELF.
//!
//! QEMU's built-in Multiboot loader refuses ELF64 files ("Cannot load x86-64
//! image, give a 32bit one"), even though Multiboot itself only cares about
//! the load addresses. Our code is happy to be loaded by a 32-bit loader:
//! everything sits below 4 GiB and the entry point is 32-bit code.
//!
//! So we rewrite just the headers. The segment bytes keep their file
//! offsets; the ELF32 header (52 bytes) and its program headers (32 bytes
//! each) fit in the space the 64-bit ones used. Section headers are dropped:
//! the loader doesn't need them.
//!
//! This does the same job as `objcopy -O elf32-i386`, without needing binutils.

use std::fmt;

const PT_LOAD: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub offset: u64,
    pub vaddr: u64,
    pub paddr: u64,
    pub filesz: u64,
    pub memsz: u64,
    pub flags: u32,
    pub align: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum ElfError {
    NotElf,
    Not64BitLittleEndianX86,
    Truncated,
    NoLoadableSegments,
    Above4GiB(u64),
    HeadersDoNotFit,
}

impl fmt::Display for ElfError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ElfError::NotElf => write!(f, "not an ELF file"),
            ElfError::Not64BitLittleEndianX86 => write!(f, "not a 64-bit little-endian x86-64 ELF"),
            ElfError::Truncated => write!(f, "file is truncated"),
            ElfError::NoLoadableSegments => write!(f, "no PT_LOAD segments"),
            ElfError::Above4GiB(a) => write!(f, "address {a:#x} is above 4 GiB, so a 32-bit loader can't load it"),
            ElfError::HeadersDoNotFit => write!(f, "32-bit headers would overlap segment data"),
        }
    }
}

impl std::error::Error for ElfError {}

fn u16_at(b: &[u8], o: usize) -> Result<u16, ElfError> {
    Ok(u16::from_le_bytes(b.get(o..o + 2).ok_or(ElfError::Truncated)?.try_into().unwrap()))
}
fn u32_at(b: &[u8], o: usize) -> Result<u32, ElfError> {
    Ok(u32::from_le_bytes(b.get(o..o + 4).ok_or(ElfError::Truncated)?.try_into().unwrap()))
}
fn u64_at(b: &[u8], o: usize) -> Result<u64, ElfError> {
    Ok(u64::from_le_bytes(b.get(o..o + 8).ok_or(ElfError::Truncated)?.try_into().unwrap()))
}

/// Entry point and loadable segments of an ELF64 x86-64 file.
pub fn parse64(file: &[u8]) -> Result<(u64, Vec<Segment>), ElfError> {
    if file.get(0..4) != Some(b"\x7fELF") {
        return Err(ElfError::NotElf);
    }
    // EI_CLASS = 2 (64-bit), EI_DATA = 1 (little endian), e_machine = 62 (x86-64)
    if file.get(4) != Some(&2) || file.get(5) != Some(&1) || u16_at(file, 18)? != 62 {
        return Err(ElfError::Not64BitLittleEndianX86);
    }
    let entry = u64_at(file, 24)?;
    let phoff = u64_at(file, 32)? as usize;
    let phentsize = u16_at(file, 54)? as usize;
    let phnum = u16_at(file, 56)? as usize;
    let mut segments = Vec::new();
    for i in 0..phnum {
        let p = phoff + i * phentsize;
        if u32_at(file, p)? != PT_LOAD {
            continue;
        }
        let seg = Segment {
            flags: u32_at(file, p + 4)?,
            offset: u64_at(file, p + 8)?,
            vaddr: u64_at(file, p + 16)?,
            paddr: u64_at(file, p + 24)?,
            filesz: u64_at(file, p + 32)?,
            memsz: u64_at(file, p + 40)?,
            align: u64_at(file, p + 48)?,
        };
        if seg.offset + seg.filesz > file.len() as u64 {
            return Err(ElfError::Truncated);
        }
        segments.push(seg);
    }
    if segments.is_empty() {
        return Err(ElfError::NoLoadableSegments);
    }
    Ok((entry, segments))
}

/// Returns the same program as an ELF32 i386 file.
pub fn to_elf32(file: &[u8]) -> Result<Vec<u8>, ElfError> {
    let (entry, segments) = parse64(file)?;
    let fits = |v: u64| if v > u32::MAX as u64 { Err(ElfError::Above4GiB(v)) } else { Ok(v as u32) };
    fits(entry)?;
    for s in &segments {
        fits(s.vaddr + s.memsz)?;
        fits(s.paddr + s.memsz)?;
    }
    let headers_end = 52 + 32 * segments.len() as u64;
    if segments.iter().any(|s| s.filesz > 0 && s.offset < headers_end) {
        return Err(ElfError::HeadersDoNotFit);
    }

    let mut out = file.to_vec();
    out[..headers_end as usize].fill(0);
    let mut h = Vec::with_capacity(headers_end as usize);
    h.extend_from_slice(b"\x7fELF");
    h.extend_from_slice(&[1, 1, 1, 0]); // 32-bit, little endian, version 1, SysV ABI
    h.extend_from_slice(&[0; 8]);
    h.extend_from_slice(&2u16.to_le_bytes()); // ET_EXEC
    h.extend_from_slice(&3u16.to_le_bytes()); // EM_386
    h.extend_from_slice(&1u32.to_le_bytes()); // EV_CURRENT
    h.extend_from_slice(&(entry as u32).to_le_bytes());
    h.extend_from_slice(&52u32.to_le_bytes()); // e_phoff: right after this header
    h.extend_from_slice(&0u32.to_le_bytes()); // e_shoff: no section headers
    h.extend_from_slice(&0u32.to_le_bytes()); // e_flags
    h.extend_from_slice(&52u16.to_le_bytes()); // e_ehsize
    h.extend_from_slice(&32u16.to_le_bytes()); // e_phentsize
    h.extend_from_slice(&(segments.len() as u16).to_le_bytes());
    h.extend_from_slice(&40u16.to_le_bytes()); // e_shentsize
    h.extend_from_slice(&0u16.to_le_bytes()); // e_shnum
    h.extend_from_slice(&0u16.to_le_bytes()); // e_shstrndx
    for s in &segments {
        h.extend_from_slice(&PT_LOAD.to_le_bytes());
        for v in [s.offset, s.vaddr, s.paddr, s.filesz, s.memsz] {
            h.extend_from_slice(&(v as u32).to_le_bytes());
        }
        h.extend_from_slice(&s.flags.to_le_bytes());
        h.extend_from_slice(&(s.align as u32).to_le_bytes());
    }
    debug_assert_eq!(h.len() as u64, headers_end);
    out[..h.len()].copy_from_slice(&h);
    // Trailing section data is no longer referenced; keep only what segments use.
    let end = segments.iter().map(|s| s.offset + s.filesz).max().unwrap() as usize;
    out.truncate(end.max(h.len()));
    Ok(out)
}

/// Finds a valid Multiboot v1 header (magic, flags, checksum summing to
/// zero) in the first 8 KiB, 4-byte aligned, as the spec requires. Returns
/// its file offset.
pub fn find_multiboot_header(file: &[u8]) -> Option<usize> {
    let limit = file.len().min(8192);
    (0..limit.saturating_sub(11)).step_by(4).find(|&o| {
        let w = |i: usize| u32::from_le_bytes(file[o + i..o + i + 4].try_into().unwrap());
        w(0) == 0x1bad_b002 && w(0).wrapping_add(w(4)).wrapping_add(w(8)) == 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A minimal ELF64 with one PT_LOAD segment at file offset 0x1000.
    fn sample(vaddr: u64, entry: u64) -> Vec<u8> {
        let mut f = vec![0u8; 0x1010];
        f[0..4].copy_from_slice(b"\x7fELF");
        f[4] = 2;
        f[5] = 1;
        f[6] = 1;
        f[16..18].copy_from_slice(&2u16.to_le_bytes());
        f[18..20].copy_from_slice(&62u16.to_le_bytes());
        f[24..32].copy_from_slice(&entry.to_le_bytes());
        f[32..40].copy_from_slice(&64u64.to_le_bytes());
        f[54..56].copy_from_slice(&56u16.to_le_bytes());
        f[56..58].copy_from_slice(&1u16.to_le_bytes());
        let p = 64;
        f[p..p + 4].copy_from_slice(&PT_LOAD.to_le_bytes());
        f[p + 4..p + 8].copy_from_slice(&5u32.to_le_bytes());
        f[p + 8..p + 16].copy_from_slice(&0x1000u64.to_le_bytes());
        f[p + 16..p + 24].copy_from_slice(&vaddr.to_le_bytes());
        f[p + 24..p + 32].copy_from_slice(&vaddr.to_le_bytes());
        f[p + 32..p + 40].copy_from_slice(&0x10u64.to_le_bytes());
        f[p + 40..p + 48].copy_from_slice(&0x2000u64.to_le_bytes());
        f[p + 48..p + 56].copy_from_slice(&0x1000u64.to_le_bytes());
        // A Multiboot header as the segment's content.
        for (i, w) in [0x1bad_b002u32, 3, 0u32.wrapping_sub(0x1bad_b002 + 3)].iter().enumerate() {
            f[0x1000 + 4 * i..0x1004 + 4 * i].copy_from_slice(&w.to_le_bytes());
        }
        f
    }

    #[test]
    fn converts_headers_and_keeps_segment_bytes_in_place() {
        let input = sample(0x10_0000, 0x10_0000);
        let out = to_elf32(&input).unwrap();
        assert_eq!(&out[0..6], b"\x7fELF\x01\x01");
        assert_eq!(u16::from_le_bytes([out[18], out[19]]), 3, "EM_386");
        assert_eq!(u32::from_le_bytes(out[24..28].try_into().unwrap()), 0x10_0000);
        // The single program header at offset 52.
        let ph = &out[52..84];
        let field = |i: usize| u32::from_le_bytes(ph[i * 4..i * 4 + 4].try_into().unwrap());
        assert_eq!((field(0), field(1), field(2), field(4), field(5)), (PT_LOAD, 0x1000, 0x10_0000, 0x10, 0x2000));
        assert_eq!(&out[0x1000..0x1010], &input[0x1000..0x1010]);
        assert_eq!(find_multiboot_header(&out), Some(0x1000));
    }

    #[test]
    fn refuses_what_a_32_bit_loader_cannot_load() {
        assert_eq!(to_elf32(&sample(0x1_0000_0000, 0x10_0000)), Err(ElfError::Above4GiB(0x1_0000_2000)));
        assert_eq!(to_elf32(&sample(0x10_0000, 0x1_0000_0000)), Err(ElfError::Above4GiB(0x1_0000_0000)));
        assert_eq!(to_elf32(b"not an elf"), Err(ElfError::NotElf));
        let mut elf32 = sample(0x10_0000, 0x10_0000);
        elf32[4] = 1;
        assert_eq!(to_elf32(&elf32), Err(ElfError::Not64BitLittleEndianX86));
        assert_eq!(to_elf32(&sample(0x10_0000, 0x10_0000)[..0x1008]), Err(ElfError::Truncated));
    }

    #[test]
    fn multiboot_header_needs_a_valid_checksum() {
        let mut f = sample(0x10_0000, 0x10_0000);
        f[0x1008] ^= 1;
        assert_eq!(find_multiboot_header(&f), None);
    }
}
