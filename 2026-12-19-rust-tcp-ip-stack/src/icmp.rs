//! ICMPv4 echo (RFC 792): enough to answer `ping`.

use crate::checksum;

pub const ECHO_REPLY: u8 = 0;
pub const ECHO_REQUEST: u8 = 8;

/// If `msg` is a valid echo request, returns the echo reply: same identifier,
/// sequence number and data, type 0, fresh checksum.
pub fn echo_reply(msg: &[u8]) -> Option<Vec<u8>> {
    if msg.len() < 8 || msg[0] != ECHO_REQUEST || msg[1] != 0 {
        return None;
    }
    if checksum::checksum(msg) != 0 {
        return None;
    }
    let mut r = msg.to_vec();
    r[0] = ECHO_REPLY;
    r[2] = 0;
    r[3] = 0;
    let c = checksum::checksum(&r);
    r[2..4].copy_from_slice(&c.to_be_bytes());
    Some(r)
}

pub fn echo_request(id: u16, seq: u16, data: &[u8]) -> Vec<u8> {
    let mut m = vec![ECHO_REQUEST, 0, 0, 0];
    m.extend_from_slice(&id.to_be_bytes());
    m.extend_from_slice(&seq.to_be_bytes());
    m.extend_from_slice(data);
    let c = checksum::checksum(&m);
    m[2..4].copy_from_slice(&c.to_be_bytes());
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reply_mirrors_request() {
        let req = echo_request(0x1234, 9, b"abcdefg"); // odd-length data
        let rep = echo_reply(&req).unwrap();
        assert_eq!(rep[0], ECHO_REPLY);
        assert_eq!(&rep[4..], &req[4..]);
        assert_eq!(checksum::checksum(&rep), 0);
    }

    #[test]
    fn ignores_bad_checksum_and_other_types() {
        let mut req = echo_request(1, 1, b"x");
        req[8] ^= 1;
        assert!(echo_reply(&req).is_none());
        let rep = echo_reply(&echo_request(1, 1, b"x")).unwrap();
        assert!(echo_reply(&rep).is_none(), "never answer a reply");
    }
}
