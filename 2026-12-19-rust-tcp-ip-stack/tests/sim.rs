//! Two of our stacks talking over a simulated, optionally hostile, Ethernet.

mod common;
use common::*;
use std::time::{Duration, Instant};
use tcpip::{icmp, stack::Error, tcb, SocketId, Stack, State};

/// Both sides write their data, close, and read until EOF.
struct Peer {
    sock: Option<SocketId>,
    to_send: Vec<u8>,
    sent: usize,
    received: Vec<u8>,
    eof: bool,
    closed: bool,
    error: Option<Error>,
    read_enabled: bool,
    stats: tcb::Stats,
}

impl Peer {
    fn new(data: Vec<u8>) -> Peer {
        Peer {
            sock: None,
            to_send: data,
            sent: 0,
            received: Vec::new(),
            eof: false,
            closed: false,
            error: None,
            read_enabled: true,
            stats: tcb::Stats::default(),
        }
    }

    fn drive(&mut self, s: &mut Stack, now: Instant) {
        let Some(id) = self.sock else { return };
        if let Some(t) = s.tcb(id) {
            self.stats = t.stats.clone();
        }
        if self.error.is_some() {
            return;
        }
        while self.sent < self.to_send.len() {
            match s.send(id, &self.to_send[self.sent..], now) {
                Ok(n) => self.sent += n,
                Err(Error::WouldBlock) => break,
                Err(e) => {
                    self.error = Some(e);
                    return;
                }
            }
        }
        if self.sent == self.to_send.len() && !self.closed {
            self.closed = true;
            s.close(id, now);
        }
        let mut buf = [0u8; 4096];
        while self.read_enabled && !self.eof {
            match s.recv(id, &mut buf, now) {
                Ok(0) => self.eof = true,
                Ok(n) => self.received.extend_from_slice(&buf[..n]),
                Err(Error::WouldBlock) => break,
                Err(e) => {
                    self.error = Some(e);
                    break;
                }
            }
        }
    }
}

fn exchange(
    seed: u64,
    imp: Impairments,
    a_len: usize,
    b_len: usize,
    limit: Duration,
) -> (Net, Peer, Peer) {
    let mut net = Net::new(seed, imp);
    net.b.listen(80).unwrap();
    let now = net.now;
    let mut pa = Peer::new(pattern(a_len, 0xa5));
    let mut pb = Peer::new(pattern(b_len, 0x5a));
    pa.sock = Some(net.a.connect(IP_B, 80, now));
    {
        let (pa, pb) = (&mut pa, &mut pb);
        net.run_until(limit, &mut |a, b, now| {
            if pb.sock.is_none() {
                pb.sock = b.accept(80);
            }
            pa.drive(a, now);
            pb.drive(b, now);
            let done = |p: &Peer, s: &Stack| {
                p.error.is_some()
                    || (p.eof
                        && p.closed
                        && p.sock
                            .is_none_or(|id| s.tcb(id).is_none_or(|t| t.all_acked())))
            };
            done(pa, a) && done(pb, b)
        });
    }
    (net, pa, pb)
}

#[test]
fn handshake_exchange_and_close_on_a_clean_link() {
    let (mut net, pa, pb) = exchange(1, Impairments::default(), 5, 7, Duration::from_secs(5));
    assert_eq!(pa.error, None);
    assert_eq!(pb.received, pattern(5, 0xa5));
    assert_eq!(pa.received, pattern(7, 0x5a));
    // The side that closed first or simultaneously ends in TIME-WAIT, then everything is reaped.
    net.run_until(Duration::from_secs(10), &mut |a, b, _| {
        a.socket_count() == 0 && b.socket_count() == 0
    });
    // Only the opening SYN found no ARP entry: one request, one reply.
    assert_eq!(net.b.stats.arp_replies_sent, 1);
}

#[test]
fn bulk_transfer_both_ways_clean() {
    let (net, pa, pb) = exchange(
        2,
        Impairments::default(),
        1_000_000,
        700_001,
        Duration::from_secs(60),
    );
    assert_eq!(pa.error, None);
    assert!(
        pb.received == pattern(1_000_000, 0xa5),
        "A->B stream corrupted"
    );
    assert!(
        pa.received == pattern(700_001, 0x5a),
        "B->A stream corrupted"
    );
    let t = net.a.tcb(pa.sock.unwrap());
    if let Some(t) = t {
        assert_eq!(t.stats.retransmit_timeouts, 0);
    }
}

#[test]
fn bulk_transfer_survives_loss_reordering_and_duplication() {
    for seed in 1..=6u64 {
        let imp = Impairments {
            loss: 0.05,
            duplicate: 0.03,
            reorder: 0.10,
        };
        let (net, pa, pb) = exchange(seed * 7919, imp, 300_000, 200_000, Duration::from_secs(300));
        assert_eq!(pa.error, None, "seed {seed}");
        assert_eq!(pb.error, None, "seed {seed}");
        assert!(
            pb.received == pattern(300_000, 0xa5),
            "seed {seed}: A->B corrupted ({} bytes)",
            pb.received.len()
        );
        assert!(
            pa.received == pattern(200_000, 0x5a),
            "seed {seed}: B->A corrupted ({} bytes)",
            pa.received.len()
        );
        assert!(net.frames_carried > 0);
        let (sa, sb) = (&pa.stats, &pb.stats);
        assert!(
            sa.retransmit_timeouts + sa.fast_retransmits > 0,
            "seed {seed}: A never retransmitted"
        );
        assert!(
            sb.out_of_order > 0,
            "seed {seed}: reordering never reached B's out-of-order queue"
        );
        assert!(
            sb.unacceptable > 0,
            "seed {seed}: no duplicate ever arrived at B"
        );
    }
}

#[test]
fn heavy_loss_still_delivers_exactly() {
    let imp = Impairments {
        loss: 0.20,
        duplicate: 0.0,
        reorder: 0.0,
    };
    let (_, pa, pb) = exchange(424242, imp, 40_000, 10, Duration::from_secs(600));
    assert_eq!(pa.error, None);
    assert!(pb.received == pattern(40_000, 0xa5));
    assert_eq!(pa.received, pattern(10, 0x5a));
}

#[test]
fn connect_to_a_closed_port_is_refused() {
    let mut net = Net::new(3, Impairments::default());
    let now = net.now;
    let id = net.a.connect(IP_B, 81, now);
    net.run_until(Duration::from_secs(2), &mut |a, _, _| {
        a.state(id) == Some(State::Closed)
    });
    let mut buf = [0u8; 8];
    let now = net.now;
    assert_eq!(
        net.a.recv(id, &mut buf, now),
        Err(Error::Tcp(tcb::Error::Refused))
    );
    assert_eq!(net.b.stats.resets_sent, 1);
}

#[test]
fn unanswered_connect_times_out_after_backoff() {
    let mut net = Net::new(4, Impairments::default());
    net.b.listen(80).unwrap();
    net.cut = true;
    let now = net.now;
    let id = net.a.connect(IP_B, 80, now);
    let took = net.run_until(Duration::from_secs(1000), &mut |a, _, _| {
        a.state(id) == Some(State::Closed)
    });
    // RTO 1 s doubling, capped at 60 s, 8 retries: 1+2+4+8+16+32+60+60+60 = 243 s.
    assert!(
        took >= Duration::from_secs(243) && took < Duration::from_secs(244),
        "{took:?}"
    );
    let now = net.now;
    assert_eq!(
        net.a.send(id, b"x", now),
        Err(Error::Tcp(tcb::Error::TimedOut))
    );
}

#[test]
fn peer_vanishing_mid_transfer_times_out() {
    let mut net = Net::new(5, Impairments::default());
    net.b.listen(80).unwrap();
    let now = net.now;
    let id = net.a.connect(IP_B, 80, now);
    net.run_until(Duration::from_secs(2), &mut |a, _, _| {
        a.state(id) == Some(State::Established)
    });
    net.cut = true;
    let mut sent = false;
    net.run_until(Duration::from_secs(400), &mut |a, _, now| {
        if !sent {
            a.send(id, &[1; 5000], now).unwrap();
            sent = true;
        }
        a.state(id) == Some(State::Closed)
    });
    assert_eq!(net.a.tcb(id).unwrap().error, Some(tcb::Error::TimedOut));
}

#[test]
fn zero_window_then_reopen_via_persist_probes() {
    let mut net = Net::new(6, Impairments::default());
    net.b.listen(80).unwrap();
    let now = net.now;
    let mut pa = Peer::new(pattern(200_000, 1));
    let mut pb = Peer::new(Vec::new());
    pb.closed = true; // B never closes, so A sits in FIN-WAIT-1 behind its unsent data
    pb.read_enabled = false; // B's application stalls; its 64 KiB window fills
    pa.sock = Some(net.a.connect(IP_B, 80, now));
    let (rpa, rpb) = (&mut pa, &mut pb);
    net.run_until(Duration::from_secs(30), &mut |a, b, now| {
        if rpb.sock.is_none() {
            rpb.sock = b.accept(80);
        }
        rpa.drive(a, now);
        rpb.sock
            .is_some_and(|id| b.tcb(id).unwrap().readable() == 65535)
    });
    // Hold the window shut long enough for several persist probes (RTO backs off).
    let before = net.a.tcb(pa.sock.unwrap()).unwrap().stats.segments_sent;
    for _ in 0..20_000 {
        let (rpa, rpb) = (&mut pa, &mut pb);
        net.step(&mut |a, b, now| {
            rpa.drive(a, now);
            rpb.drive(b, now);
        });
    }
    let probes = net.a.tcb(pa.sock.unwrap()).unwrap().stats.segments_sent - before;
    assert!(
        (3..=12).contains(&probes),
        "expected a few backed-off probes in 20 s, got {probes}"
    );
    let t = net.a.tcb(pa.sock.unwrap()).unwrap();
    assert_eq!(
        (t.state, t.error),
        (State::FinWait1, None),
        "a live peer must not time out"
    );
    // The application reads again: the window reopens and the rest flows.
    pb.read_enabled = true;
    let (rpa, rpb) = (&mut pa, &mut pb);
    net.run_until(Duration::from_secs(120), &mut |a, b, now| {
        rpa.drive(a, now);
        rpb.drive(b, now);
        rpb.eof
    });
    assert!(pb.received == pattern(200_000, 1));
}

#[test]
fn backlog_limits_half_open_connections() {
    let mut net = Net::new(7, Impairments::default());
    net.b.listen(80).unwrap();
    let now = net.now;
    let ids: Vec<_> = (0..12).map(|_| net.a.connect(IP_B, 80, now)).collect();
    net.run_until(Duration::from_secs(1), &mut |a, _, _| {
        ids.iter()
            .filter(|&&i| a.state(i) == Some(State::Established))
            .count()
            == 8
    });
    // The other four stay in SYN-SENT; their SYNs are dropped, not refused.
    for _ in 0..200 {
        net.step(&mut |_, _, _| {});
    }
    let established = ids
        .iter()
        .filter(|&&i| net.a.state(i) == Some(State::Established))
        .count();
    let syn_sent = ids
        .iter()
        .filter(|&&i| net.a.state(i) == Some(State::SynSent))
        .count();
    assert_eq!((established, syn_sent), (8, 4));
    // Accepting frees backlog slots; the retransmitted SYNs then get in.
    let mut accepted = Vec::new();
    net.run_until(Duration::from_secs(5), &mut |a, b, _| {
        while let Some(id) = b.accept(80) {
            accepted.push(id);
        }
        accepted.len() == 12 && ids.iter().all(|&i| a.state(i) == Some(State::Established))
    });
}

#[test]
fn ping_through_the_stack() {
    let mut net = Net::new(8, Impairments::default());
    // Hand-build an echo request from A's side: A's stack has no ping API, so craft the frame.
    let req = icmp::echo_request(0x77, 1, b"are you there?");
    let ip = tcpip::ipv4::build(
        &tcpip::ipv4::Header {
            src: IP_A,
            dst: IP_B,
            proto: 1,
            ttl: 64,
            id: 9,
        },
        &req,
    );
    let frame = tcpip::ether::build(
        [2, 0, 0, 0, 0, 2],
        [2, 0, 0, 0, 0, 1],
        tcpip::ether::ETHERTYPE_IPV4,
        &ip,
    );
    let now = net.now;
    net.b.receive(&frame, now);
    let reply = net
        .b
        .pop_frame()
        .expect("B learned A's MAC from the request and replied at once");
    let f = tcpip::ether::parse(&reply).unwrap();
    assert_eq!(f.dst, [2, 0, 0, 0, 0, 1]);
    let (h, body) = tcpip::ipv4::parse(f.payload).unwrap();
    assert_eq!((h.src, h.dst), (IP_B, IP_A));
    assert_eq!(body[0], icmp::ECHO_REPLY);
    assert_eq!(&body[4..], &req[4..]);
}

#[test]
fn frames_for_other_hosts_are_ignored() {
    let mut net = Net::new(9, Impairments::default());
    let req = icmp::echo_request(1, 1, b"x");
    let ip = tcpip::ipv4::build(
        &tcpip::ipv4::Header {
            src: IP_A,
            dst: std::net::Ipv4Addr::new(10, 9, 0, 3),
            proto: 1,
            ttl: 64,
            id: 9,
        },
        &req,
    );
    let now = net.now;
    net.b.receive(
        &tcpip::ether::build([2, 0, 0, 0, 0, 2], [2, 0, 0, 0, 0, 1], 0x0800, &ip),
        now,
    );
    net.b.receive(
        &tcpip::ether::build([2, 0, 0, 0, 0, 9], [2, 0, 0, 0, 0, 1], 0x0800, &ip),
        now,
    );
    assert!(net.b.pop_frame().is_none());
    assert_eq!(net.b.stats.dropped, 2);
}

#[test]
fn arp_only_learns_from_packets_aimed_at_us() {
    use std::net::Ipv4Addr;
    let mut net = Net::new(10, Impairments::default());
    let (c, d) = (Ipv4Addr::new(10, 9, 0, 5), Ipv4Addr::new(10, 9, 0, 6));
    let arp = |op, smac: [u8; 6], sip, tip| {
        let p = tcpip::arp::Packet {
            op,
            sender_mac: smac,
            sender_ip: sip,
            target_mac: [0; 6],
            target_ip: tip,
        };
        tcpip::ether::build(
            tcpip::ether::BROADCAST,
            smac,
            tcpip::ether::ETHERTYPE_ARP,
            &p.to_bytes(),
        )
    };
    let now = net.now;
    // C asks the broadcast domain about D. Not our business: RFC 826 says don't add C.
    net.b.receive(&arp(1, [2, 0, 0, 0, 0, 5], c, d), now);
    assert_eq!(net.b.arp_lookup(c), None);
    assert!(net.b.pop_frame().is_none());
    // C asks for us: we learn C and answer.
    net.b.receive(&arp(1, [2, 0, 0, 0, 0, 5], c, IP_B), now);
    assert_eq!(net.b.arp_lookup(c), Some([2, 0, 0, 0, 0, 5]));
    assert!(net.b.pop_frame().is_some());
    // C's MAC changes and C talks to D again: an entry we already have IS refreshed.
    net.b.receive(&arp(1, [2, 0, 0, 0, 0, 0x55], c, d), now);
    assert_eq!(net.b.arp_lookup(c), Some([2, 0, 0, 0, 0, 0x55]));
}

#[test]
fn fin_wait_2_times_out_when_the_peer_never_closes() {
    let mut net = Net::new(11, Impairments::default());
    net.b.listen(80).unwrap();
    let now = net.now;
    let id = net.a.connect(IP_B, 80, now);
    let mut b_sock = None;
    net.run_until(Duration::from_secs(2), &mut |a, b, _| {
        b_sock = b_sock.or_else(|| b.accept(80));
        a.state(id) == Some(State::Established) && b_sock.is_some()
    });
    let now = net.now;
    net.a.close(id, now);
    net.run_until(Duration::from_secs(1), &mut |a, _, _| {
        a.state(id) == Some(State::FinWait2)
    });
    // B's application keeps its socket open forever (CLOSE-WAIT). A gives up after 60 s.
    let took = net.run_until(Duration::from_secs(70), &mut |a, _, _| {
        a.socket_count() == 0
    });
    assert!(took >= Duration::from_secs(59), "{took:?}");
    assert_eq!(net.b.state(b_sock.unwrap()), Some(State::CloseWait));
}
