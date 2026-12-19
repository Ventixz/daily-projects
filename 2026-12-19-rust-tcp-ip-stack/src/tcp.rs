//! TCP segments on the wire (RFC 9293 section 3.1) and sequence-number arithmetic.

use crate::checksum;
use crate::ipv4::PROTO_TCP;
use std::net::Ipv4Addr;

pub const FIN: u8 = 0x01;
pub const SYN: u8 = 0x02;
pub const RST: u8 = 0x04;
pub const PSH: u8 = 0x08;
pub const ACK: u8 = 0x10;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Segment {
    pub src_port: u16,
    pub dst_port: u16,
    pub seq: u32,
    pub ack: u32,
    pub flags: u8,
    pub window: u16,
    /// The Maximum Segment Size option; only meaningful on SYNs.
    pub mss: Option<u16>,
    pub payload: Vec<u8>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    BadDataOffset,
    BadChecksum,
    BadOption,
}

impl Segment {
    pub fn has(&self, f: u8) -> bool {
        self.flags & f != 0
    }

    /// Sequence space the segment occupies: its data plus one for SYN and one for FIN.
    pub fn seq_len(&self) -> u32 {
        self.payload.len() as u32 + self.has(SYN) as u32 + self.has(FIN) as u32
    }

    pub fn parse(src: Ipv4Addr, dst: Ipv4Addr, b: &[u8]) -> Result<Segment, Error> {
        if b.len() < 20 {
            return Err(Error::Truncated);
        }
        let off = (b[12] >> 4) as usize * 4;
        if off < 20 || off > b.len() {
            return Err(Error::BadDataOffset);
        }
        if b.len() > u16::MAX as usize {
            return Err(Error::Truncated);
        }
        let acc = checksum::pseudo_header(src.octets(), dst.octets(), PROTO_TCP, b.len() as u16);
        if checksum::finish(checksum::add(acc, b)) != 0 {
            return Err(Error::BadChecksum);
        }
        let mut mss = None;
        let mut opts = &b[20..off];
        while let Some(&kind) = opts.first() {
            match kind {
                0 => break,             // end of option list
                1 => opts = &opts[1..], // no-op padding
                _ => {
                    let len = *opts.get(1).ok_or(Error::BadOption)? as usize;
                    if len < 2 || len > opts.len() {
                        return Err(Error::BadOption);
                    }
                    if kind == 2 {
                        if len != 4 {
                            return Err(Error::BadOption);
                        }
                        mss = Some(u16::from_be_bytes([opts[2], opts[3]]));
                    }
                    // Window scale, SACK and timestamps are skipped. We never send them in our
                    // SYN, so by RFC 7323/2018 the peer must not use them on this connection.
                    opts = &opts[len..];
                }
            }
        }
        let u32_at = |o: usize| u32::from_be_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]]);
        Ok(Segment {
            src_port: u16::from_be_bytes([b[0], b[1]]),
            dst_port: u16::from_be_bytes([b[2], b[3]]),
            seq: u32_at(4),
            ack: u32_at(8),
            flags: b[13] & 0x3f,
            window: u16::from_be_bytes([b[14], b[15]]),
            mss,
            payload: b[off..].to_vec(),
        })
    }

    pub fn build(&self, src: Ipv4Addr, dst: Ipv4Addr) -> Vec<u8> {
        let hlen = if self.mss.is_some() { 24 } else { 20 };
        let mut b = Vec::with_capacity(hlen + self.payload.len());
        b.extend_from_slice(&self.src_port.to_be_bytes());
        b.extend_from_slice(&self.dst_port.to_be_bytes());
        b.extend_from_slice(&self.seq.to_be_bytes());
        b.extend_from_slice(&self.ack.to_be_bytes());
        b.push(((hlen / 4) as u8) << 4);
        b.push(self.flags);
        b.extend_from_slice(&self.window.to_be_bytes());
        b.extend_from_slice(&[0, 0, 0, 0]); // checksum, urgent pointer
        if let Some(m) = self.mss {
            b.extend_from_slice(&[2, 4]);
            b.extend_from_slice(&m.to_be_bytes());
        }
        b.extend_from_slice(&self.payload);
        let acc = checksum::pseudo_header(src.octets(), dst.octets(), PROTO_TCP, b.len() as u16);
        let c = checksum::finish(checksum::add(acc, &b));
        b[16..18].copy_from_slice(&c.to_be_bytes());
        b
    }
}

/// Sequence numbers live on a 2^32 circle. `a < b` means b is less than 2^31 ahead of a.
pub fn lt(a: u32, b: u32) -> bool {
    (a.wrapping_sub(b) as i32) < 0
}
pub fn le(a: u32, b: u32) -> bool {
    a == b || lt(a, b)
}
pub fn gt(a: u32, b: u32) -> bool {
    lt(b, a)
}
pub fn ge(a: u32, b: u32) -> bool {
    le(b, a)
}
/// `start <= x < start + len`, on the circle.
pub fn in_window(x: u32, start: u32, len: u32) -> bool {
    x.wrapping_sub(start) < len
}

pub fn flags_str(f: u8) -> String {
    let names = [(SYN, 'S'), (ACK, '.'), (FIN, 'F'), (RST, 'R'), (PSH, 'P')];
    names
        .iter()
        .filter(|(b, _)| f & b != 0)
        .map(|(_, c)| *c)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
    const B: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 2);

    #[test]
    fn round_trip_with_mss() {
        let s = Segment {
            src_port: 40000,
            dst_port: 7,
            seq: 0xfffffff0,
            ack: 12,
            flags: SYN | ACK,
            window: 65535,
            mss: Some(1460),
            payload: b"odd".to_vec(),
        };
        let b = s.build(A, B);
        assert_eq!(Segment::parse(A, B, &b).unwrap(), s);
        assert_eq!(s.seq_len(), 4);
    }

    #[test]
    fn checksum_covers_the_pseudo_header() {
        let b = Segment {
            src_port: 1,
            dst_port: 2,
            flags: ACK,
            ..Default::default()
        }
        .build(A, B);
        // Swapping source and destination would NOT be caught: one's-complement addition
        // is commutative, so the pseudo-header sums the same. A different address is.
        assert!(Segment::parse(B, A, &b).is_ok());
        assert_eq!(
            Segment::parse(A, Ipv4Addr::new(10, 0, 0, 3), &b),
            Err(Error::BadChecksum)
        );
        let mut c = b.clone();
        c[13] ^= FIN;
        assert_eq!(Segment::parse(A, B, &c), Err(Error::BadChecksum));
    }

    #[test]
    fn parses_linux_syn_options_and_ignores_the_rest() {
        // MSS 1460, SACK permitted, timestamps, NOP, window scale 7: what Linux puts in a SYN.
        let opts = [
            2, 4, 0x05, 0xb4, 4, 2, 8, 10, 0, 0, 0, 1, 0, 0, 0, 0, 1, 3, 3, 7,
        ];
        let mut b = Segment {
            src_port: 5,
            dst_port: 80,
            seq: 1,
            flags: SYN,
            window: 64240,
            ..Default::default()
        }
        .build(A, B);
        b[12] = (((20 + opts.len()) / 4) << 4) as u8;
        b.extend_from_slice(&opts);
        b[16] = 0;
        b[17] = 0;
        let acc = checksum::pseudo_header(A.octets(), B.octets(), PROTO_TCP, b.len() as u16);
        let c = checksum::finish(checksum::add(acc, &b));
        b[16..18].copy_from_slice(&c.to_be_bytes());
        let s = Segment::parse(A, B, &b).unwrap();
        assert_eq!(s.mss, Some(1460));
        assert!(s.payload.is_empty());
    }

    #[test]
    fn malformed_options_are_rejected_not_overrun() {
        for opts in [
            [2u8, 4, 5, 0xb4, 8, 0, 0, 0],
            [2, 9, 5, 0xb4, 0, 0, 0, 0],
            [2, 3, 5, 0, 0, 0, 0, 0],
            [3, 1, 0, 0, 0, 0, 0, 0],
        ] {
            let mut b = Segment::default().build(A, B);
            b[12] = 7 << 4;
            b.extend_from_slice(&opts);
            b[16] = 0;
            b[17] = 0;
            let acc = checksum::pseudo_header(A.octets(), B.octets(), PROTO_TCP, b.len() as u16);
            let c = checksum::finish(checksum::add(acc, &b));
            b[16..18].copy_from_slice(&c.to_be_bytes());
            assert_eq!(Segment::parse(A, B, &b), Err(Error::BadOption), "{opts:?}");
        }
    }

    #[test]
    fn data_offset_bounds() {
        let mut b = Segment::default().build(A, B);
        b[12] = 15 << 4; // 60-byte header in a 20-byte segment
        assert_eq!(Segment::parse(A, B, &b), Err(Error::BadDataOffset));
        b[12] = 4 << 4;
        assert_eq!(Segment::parse(A, B, &b), Err(Error::BadDataOffset));
    }

    #[test]
    fn sequence_comparisons_wrap() {
        assert!(lt(0xffff_fff0, 5));
        assert!(gt(5, 0xffff_fff0));
        assert!(le(7, 7) && ge(7, 7));
        assert!(!lt(5, 0xffff_fff0));
        assert!(in_window(2, 0xffff_ffff, 4));
        assert!(!in_window(3, 0xffff_ffff, 4));
        assert!(!in_window(0xffff_fffe, 0xffff_ffff, 4));
    }
}
