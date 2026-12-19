//! Ethernet II frames: destination MAC, source MAC, EtherType, payload.
//! The TAP device hands us frames without the preamble or the trailing CRC.

pub type Mac = [u8; 6];

pub const BROADCAST: Mac = [0xff; 6];
pub const ETHERTYPE_IPV4: u16 = 0x0800;
pub const ETHERTYPE_ARP: u16 = 0x0806;
pub const HEADER_LEN: usize = 14;

#[derive(Debug, PartialEq, Eq)]
pub struct Frame<'a> {
    pub dst: Mac,
    pub src: Mac,
    pub ethertype: u16,
    pub payload: &'a [u8],
}

pub fn parse(buf: &[u8]) -> Option<Frame<'_>> {
    if buf.len() < HEADER_LEN {
        return None;
    }
    let ethertype = u16::from_be_bytes([buf[12], buf[13]]);
    // Values below 0x0600 are 802.3 lengths, not EtherTypes. We only speak Ethernet II.
    if ethertype < 0x0600 {
        return None;
    }
    Some(Frame {
        dst: buf[0..6].try_into().unwrap(),
        src: buf[6..12].try_into().unwrap(),
        ethertype,
        payload: &buf[HEADER_LEN..],
    })
}

pub fn build(dst: Mac, src: Mac, ethertype: u16, payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(HEADER_LEN + payload.len());
    f.extend_from_slice(&dst);
    f.extend_from_slice(&src);
    f.extend_from_slice(&ethertype.to_be_bytes());
    f.extend_from_slice(payload);
    f
}

pub fn fmt_mac(m: &Mac) -> String {
    m.iter()
        .map(|b| format!("{b:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let f = build(BROADCAST, [2, 0, 0, 0, 0, 1], ETHERTYPE_ARP, &[1, 2, 3]);
        let p = parse(&f).unwrap();
        assert_eq!(p.dst, BROADCAST);
        assert_eq!(p.src, [2, 0, 0, 0, 0, 1]);
        assert_eq!(p.ethertype, ETHERTYPE_ARP);
        assert_eq!(p.payload, &[1, 2, 3]);
    }

    #[test]
    fn rejects_short_and_8023() {
        assert!(parse(&[0; 13]).is_none());
        let f = build(BROADCAST, BROADCAST, 0x05dc, &[]);
        assert!(parse(&f).is_none());
    }
}
