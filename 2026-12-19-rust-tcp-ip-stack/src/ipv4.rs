//! IPv4 header parsing and building (RFC 791).

use crate::checksum;
use std::net::Ipv4Addr;

pub const PROTO_ICMP: u8 = 1;
pub const PROTO_TCP: u8 = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub src: Ipv4Addr,
    pub dst: Ipv4Addr,
    pub proto: u8,
    pub ttl: u8,
    pub id: u16,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    Truncated,
    NotV4,
    BadHeaderLength,
    BadTotalLength,
    BadChecksum,
    Fragment,
}

/// Validates a datagram and returns the header and the payload.
///
/// The payload is cut at the IP total length, not at the end of the buffer: an Ethernet
/// frame is padded to 60 bytes, and that padding must never reach TCP.
pub fn parse(b: &[u8]) -> Result<(Header, &[u8]), Error> {
    if b.len() < 20 {
        return Err(Error::Truncated);
    }
    if b[0] >> 4 != 4 {
        return Err(Error::NotV4);
    }
    let ihl = (b[0] & 0x0f) as usize * 4;
    if ihl < 20 || ihl > b.len() {
        return Err(Error::BadHeaderLength);
    }
    let total = u16::from_be_bytes([b[2], b[3]]) as usize;
    if total < ihl || total > b.len() {
        return Err(Error::BadTotalLength);
    }
    if checksum::checksum(&b[..ihl]) != 0 {
        return Err(Error::BadChecksum);
    }
    let flags_frag = u16::from_be_bytes([b[6], b[7]]);
    let more_fragments = flags_frag & 0x2000 != 0;
    let offset = flags_frag & 0x1fff;
    // No reassembly: TCP here never sends more than an MSS, and we ask the peer for the same.
    if more_fragments || offset != 0 {
        return Err(Error::Fragment);
    }
    let h = Header {
        id: u16::from_be_bytes([b[4], b[5]]),
        ttl: b[8],
        proto: b[9],
        src: Ipv4Addr::new(b[12], b[13], b[14], b[15]),
        dst: Ipv4Addr::new(b[16], b[17], b[18], b[19]),
    };
    Ok((h, &b[ihl..total]))
}

/// Builds a 20-byte header (no options) with Don't Fragment set, followed by the payload.
pub fn build(h: &Header, payload: &[u8]) -> Vec<u8> {
    let total = 20 + payload.len();
    assert!(total <= u16::MAX as usize, "datagram too large");
    let mut b = Vec::with_capacity(total);
    b.push(0x45);
    b.push(0);
    b.extend_from_slice(&(total as u16).to_be_bytes());
    b.extend_from_slice(&h.id.to_be_bytes());
    b.extend_from_slice(&0x4000u16.to_be_bytes()); // DF
    b.push(h.ttl);
    b.push(h.proto);
    b.extend_from_slice(&[0, 0]);
    b.extend_from_slice(&h.src.octets());
    b.extend_from_slice(&h.dst.octets());
    let c = checksum::checksum(&b);
    b[10..12].copy_from_slice(&c.to_be_bytes());
    b.extend_from_slice(payload);
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Header {
        Header {
            src: Ipv4Addr::new(10, 0, 0, 2),
            dst: Ipv4Addr::new(10, 0, 0, 1),
            proto: PROTO_TCP,
            ttl: 64,
            id: 7,
        }
    }

    #[test]
    fn round_trip_and_padding_is_cut() {
        let mut d = build(&sample(), b"hello");
        d.extend_from_slice(&[0; 21]); // Ethernet minimum-frame padding
        let (h, p) = parse(&d).unwrap();
        assert_eq!(h, sample());
        assert_eq!(p, b"hello");
    }

    #[test]
    fn rejects_corruption() {
        let d = build(&sample(), b"x");
        for i in 0..20 {
            let mut c = d.clone();
            c[i] ^= 0x10;
            assert!(
                parse(&c).is_err(),
                "flipping a bit in byte {i} went unnoticed"
            );
        }
        assert_eq!(parse(&d[..19]), Err(Error::Truncated));
        let mut long = d.clone();
        long[3] += 1; // total length beyond the buffer
        let c = checksum::checksum(&{
            let mut h = long[..20].to_vec();
            h[10] = 0;
            h[11] = 0;
            h
        });
        long[10..12].copy_from_slice(&c.to_be_bytes());
        assert_eq!(parse(&long), Err(Error::BadTotalLength));
    }

    #[test]
    fn rejects_fragments() {
        let mut d = build(&sample(), b"x");
        d[6] = 0x20; // MF, clearing DF
        d[10] = 0;
        d[11] = 0;
        let c = checksum::checksum(&d[..20]);
        d[10..12].copy_from_slice(&c.to_be_bytes());
        assert_eq!(parse(&d), Err(Error::Fragment));
    }
}
