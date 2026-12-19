//! ARP for IPv4 over Ethernet (RFC 826).

use crate::ether::Mac;
use std::net::Ipv4Addr;

pub const OP_REQUEST: u16 = 1;
pub const OP_REPLY: u16 = 2;
const LEN: usize = 28;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Packet {
    pub op: u16,
    pub sender_mac: Mac,
    pub sender_ip: Ipv4Addr,
    pub target_mac: Mac,
    pub target_ip: Ipv4Addr,
}

pub fn parse(b: &[u8]) -> Option<Packet> {
    if b.len() < LEN {
        return None;
    }
    let htype = u16::from_be_bytes([b[0], b[1]]);
    let ptype = u16::from_be_bytes([b[2], b[3]]);
    // Hardware Ethernet (1), protocol IPv4, 6-byte and 4-byte addresses. Anything else is not for us.
    if htype != 1 || ptype != 0x0800 || b[4] != 6 || b[5] != 4 {
        return None;
    }
    let ip = |o: usize| Ipv4Addr::new(b[o], b[o + 1], b[o + 2], b[o + 3]);
    Some(Packet {
        op: u16::from_be_bytes([b[6], b[7]]),
        sender_mac: b[8..14].try_into().unwrap(),
        sender_ip: ip(14),
        target_mac: b[18..24].try_into().unwrap(),
        target_ip: ip(24),
    })
}

impl Packet {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut b = Vec::with_capacity(LEN);
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend_from_slice(&0x0800u16.to_be_bytes());
        b.push(6);
        b.push(4);
        b.extend_from_slice(&self.op.to_be_bytes());
        b.extend_from_slice(&self.sender_mac);
        b.extend_from_slice(&self.sender_ip.octets());
        b.extend_from_slice(&self.target_mac);
        b.extend_from_slice(&self.target_ip.octets());
        b
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_a_captured_request() {
        // "Who has 10.0.0.2? Tell 10.0.0.1", as Linux sends it.
        let b = [
            0x00, 0x01, 0x08, 0x00, 0x06, 0x04, 0x00, 0x01, 0x6a, 0x3b, 0x11, 0x22, 0x33, 0x44, 10,
            0, 0, 1, 0, 0, 0, 0, 0, 0, 10, 0, 0, 2,
        ];
        let p = parse(&b).unwrap();
        assert_eq!(p.op, OP_REQUEST);
        assert_eq!(p.sender_ip, Ipv4Addr::new(10, 0, 0, 1));
        assert_eq!(p.target_ip, Ipv4Addr::new(10, 0, 0, 2));
        assert_eq!(p.to_bytes(), b);
    }

    #[test]
    fn rejects_other_hardware_and_protocols() {
        let mut b = Packet {
            op: OP_REPLY,
            sender_mac: [1; 6],
            sender_ip: Ipv4Addr::LOCALHOST,
            target_mac: [2; 6],
            target_ip: Ipv4Addr::LOCALHOST,
        }
        .to_bytes();
        assert!(parse(&b).is_some());
        b[3] = 0xdd; // IPv6 as protocol type
        assert!(parse(&b).is_none());
        assert!(parse(&b[..27]).is_none());
    }
}
