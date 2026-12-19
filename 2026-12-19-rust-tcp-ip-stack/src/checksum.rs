//! The Internet checksum (RFC 1071): the one's-complement of the one's-complement
//! sum of the data taken as big-endian 16-bit words.

/// Adds `data` to a running sum. An odd trailing byte is padded with a zero byte.
/// The sum is kept unfolded in a u64, so callers can chain pieces (pseudo-header,
/// header, payload) as long as every piece but the last has even length.
pub fn add(mut acc: u64, data: &[u8]) -> u64 {
    let mut chunks = data.chunks_exact(2);
    for c in &mut chunks {
        acc += u16::from_be_bytes([c[0], c[1]]) as u64;
    }
    if let [last] = chunks.remainder() {
        acc += (*last as u64) << 8;
    }
    acc
}

/// Folds the carries back into 16 bits and complements.
pub fn finish(mut acc: u64) -> u16 {
    while acc >> 16 != 0 {
        acc = (acc & 0xffff) + (acc >> 16);
    }
    !(acc as u16)
}

pub fn checksum(data: &[u8]) -> u16 {
    finish(add(0, data))
}

/// The TCP/UDP pseudo-header: source, destination, zero, protocol, length.
pub fn pseudo_header(src: [u8; 4], dst: [u8; 4], proto: u8, len: u16) -> u64 {
    let mut acc = add(0, &src);
    acc = add(acc, &dst);
    acc += proto as u64;
    acc += len as u64;
    acc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc1071_worked_example() {
        // RFC 1071 section 3: the bytes 00 01 f2 03 f4 f5 f6 f7 sum to ddf2.
        let d = [0x00, 0x01, 0xf2, 0x03, 0xf4, 0xf5, 0xf6, 0xf7];
        assert_eq!(finish(add(0, &d)), !0xddf2);
    }

    #[test]
    fn known_ipv4_header() {
        // A captured header whose checksum field holds b861.
        let mut h = [
            0x45, 0x00, 0x00, 0x73, 0x00, 0x00, 0x40, 0x00, 0x40, 0x11, 0xb8, 0x61, 0xc0, 0xa8,
            0x00, 0x01, 0xc0, 0xa8, 0x00, 0xc7,
        ];
        assert_eq!(checksum(&h), 0, "a correct header sums to zero");
        h[10] = 0;
        h[11] = 0;
        assert_eq!(checksum(&h), 0xb861);
    }

    #[test]
    fn odd_length_pads_with_zero() {
        assert_eq!(checksum(&[0xab]), checksum(&[0xab, 0x00]));
    }

    #[test]
    fn chaining_equals_one_pass() {
        let a: Vec<u8> = (0..200u32).map(|i| (i * 7) as u8).collect();
        let whole = checksum(&a);
        let split = finish(add(add(0, &a[..64]), &a[64..]));
        assert_eq!(whole, split);
    }
}
