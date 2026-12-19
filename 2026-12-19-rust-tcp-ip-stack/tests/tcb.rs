//! The connection state machine on its own: two TCBs wired back to back, no IP, no clock
//! but the one we move by hand.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};
use tcpip::tcb::{self, Config, State, Tcb};
use tcpip::tcp::{Segment, ACK, FIN, RST, SYN};

const IA: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
const IB: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 2);

fn cfg() -> Config {
    Config {
        msl: Duration::from_millis(100),
        ..Config::default()
    }
}

/// Delivers everything each side has queued to the other until both go quiet.
/// Returns every segment that crossed, as (from_a, segment).
fn pump(a: &mut Tcb, b: &mut Tcb, now: Instant) -> Vec<(bool, Segment)> {
    let mut log = Vec::new();
    for _ in 0..10_000 {
        a.transmit(now);
        b.transmit(now);
        let (sa, sb) = (a.take_output(), b.take_output());
        if sa.is_empty() && sb.is_empty() {
            return log;
        }
        for s in sa {
            b.on_segment(&s, now);
            log.push((true, s));
        }
        for s in sb {
            a.on_segment(&s, now);
            log.push((false, s));
        }
    }
    panic!("never went quiet");
}

/// A connects to B: A's SYN is handed to `Tcb::accept` the way the stack's listener would.
fn open(iss_a: u32, iss_b: u32, now: Instant) -> (Tcb, Tcb) {
    let mut a = Tcb::connect(cfg(), (IA, 40000), (IB, 80), iss_a);
    a.transmit(now);
    let syn = a.take_output().remove(0);
    assert!(syn.has(SYN) && !syn.has(ACK));
    let mut b = Tcb::accept(cfg(), (IB, 80), (IA, 40000), iss_b, &syn);
    pump(&mut a, &mut b, now);
    assert_eq!((a.state, b.state), (State::Established, State::Established));
    (a, b)
}

fn read_all(t: &mut Tcb) -> Vec<u8> {
    let mut v = vec![0; t.readable()];
    let n = t.read(&mut v);
    v.truncate(n);
    v
}

#[test]
fn transfer_across_sequence_number_wraparound() {
    let now = Instant::now();
    // Both ISNs sit just below 2^32, so the data crosses zero in both directions.
    let (mut a, mut b) = open(0xffff_ff00, 0xffff_fff0, now);
    let data: Vec<u8> = (0..20_000u32).map(|i| (i % 251) as u8).collect();
    let mut sent = 0;
    let mut got = Vec::new();
    for round in 0.. {
        if got.len() >= data.len() {
            break;
        }
        assert!(
            round < 100,
            "transfer stalled at {} of {} bytes",
            got.len(),
            data.len()
        );
        sent += a.write(&data[sent..]).unwrap();
        b.write(b"ack-traffic").unwrap();
        pump(&mut a, &mut b, now);
        got.extend(read_all(&mut b));
        read_all(&mut a);
    }
    assert_eq!(got, data);
    assert!(
        a.seq_state().0 < 0x1_0000,
        "snd_una wrapped past zero: {:x}",
        a.seq_state().0
    );
    a.close();
    b.close();
    pump(&mut a, &mut b, now);
    assert!(matches!(a.state, State::TimeWait | State::Closed));
}

#[test]
fn blind_rst_gets_a_challenge_ack_exact_rst_resets() {
    let now = Instant::now();
    let (a, mut b) = open(1000, 5000, now);
    let (_, _, _, rcv_nxt) = b.seq_state();
    let mut rst = Segment {
        src_port: 40000,
        dst_port: 80,
        seq: rcv_nxt + 100,
        flags: RST,
        ..Default::default()
    };
    b.on_segment(&rst, now);
    assert_eq!(
        b.state,
        State::Established,
        "in-window but inexact RST must not reset (RFC 5961)"
    );
    b.transmit(now);
    let out = b.take_output();
    assert_eq!(out.len(), 1);
    assert!(
        out[0].has(ACK) && out[0].ack == rcv_nxt,
        "challenge ACK carries rcv_nxt"
    );
    assert_eq!(b.stats.challenge_acks, 1);
    // The real peer answers a challenge ACK with an exact RST. That one is believed.
    rst.seq = rcv_nxt;
    b.on_segment(&rst, now);
    assert_eq!((b.state, b.error), (State::Closed, Some(tcb::Error::Reset)));
    let _ = a;
}

#[test]
fn out_of_window_rst_is_ignored_silently() {
    let now = Instant::now();
    let (_a, mut b) = open(1, 2, now);
    let (_, _, _, rcv_nxt) = b.seq_state();
    b.on_segment(
        &Segment {
            seq: rcv_nxt.wrapping_add(1 << 30),
            flags: RST,
            ..Default::default()
        },
        now,
    );
    b.transmit(now);
    assert_eq!(b.state, State::Established);
    assert!(b.take_output().is_empty(), "never answer a RST");
}

#[test]
fn syn_on_an_open_connection_gets_a_challenge_ack() {
    let now = Instant::now();
    let (_a, mut b) = open(1, 2, now);
    let (_, _, _, rcv_nxt) = b.seq_state();
    b.on_segment(
        &Segment {
            seq: rcv_nxt + 5,
            flags: SYN,
            ..Default::default()
        },
        now,
    );
    b.transmit(now);
    assert_eq!(b.state, State::Established);
    let out = b.take_output();
    assert!(out.len() == 1 && out[0].flags == ACK);
}

#[test]
fn ack_for_unsent_data_is_answered_and_dropped() {
    let now = Instant::now();
    let (_a, mut b) = open(1, 2, now);
    let (una, _, _, rcv_nxt) = b.seq_state();
    b.on_segment(
        &Segment {
            seq: rcv_nxt,
            ack: una + 1000,
            flags: ACK,
            payload: b"zzz".to_vec(),
            ..Default::default()
        },
        now,
    );
    assert_eq!(
        b.readable(),
        0,
        "data riding on a bogus ACK is not accepted"
    );
    assert_eq!(b.seq_state().0, una);
}

#[test]
fn simultaneous_open() {
    let now = Instant::now();
    let mut a = Tcb::connect(cfg(), (IA, 5000), (IB, 6000), 100);
    let mut b = Tcb::connect(cfg(), (IB, 6000), (IA, 5000), 900);
    let log = pump(&mut a, &mut b, now);
    assert_eq!((a.state, b.state), (State::Established, State::Established));
    // SYN, SYN, then each side's SYN-ACK: RFC 9293 figure 8.
    let synacks = log.iter().filter(|(_, s)| s.has(SYN) && s.has(ACK)).count();
    assert_eq!(synacks, 2);
    a.write(b"ping").unwrap();
    pump(&mut a, &mut b, now);
    assert_eq!(read_all(&mut b), b"ping");
}

#[test]
fn simultaneous_close_goes_through_closing() {
    let now = Instant::now();
    let (mut a, mut b) = open(10, 20, now);
    a.close();
    b.close();
    a.transmit(now);
    b.transmit(now);
    let (fa, fb) = (a.take_output(), b.take_output());
    for s in &fb {
        a.on_segment(s, now);
    }
    for s in &fa {
        b.on_segment(s, now);
    }
    assert_eq!((a.state, b.state), (State::Closing, State::Closing));
    pump(&mut a, &mut b, now);
    assert_eq!((a.state, b.state), (State::TimeWait, State::TimeWait));
    let later = now + Duration::from_millis(201);
    a.on_timer(later);
    b.on_timer(later);
    assert_eq!((a.state, b.state), (State::Closed, State::Closed));
}

#[test]
fn passive_close_last_ack_then_closed() {
    let now = Instant::now();
    let (mut a, mut b) = open(10, 20, now);
    a.close();
    pump(&mut a, &mut b, now);
    assert_eq!((a.state, b.state), (State::FinWait2, State::CloseWait));
    assert!(b.at_eof());
    b.write(b"late reply").unwrap();
    b.close();
    assert_eq!(b.state, State::LastAck);
    pump(&mut a, &mut b, now);
    assert_eq!((a.state, b.state), (State::TimeWait, State::Closed));
    assert_eq!(
        read_all(&mut a),
        b"late reply",
        "data after the peer's FIN still arrives"
    );
}

#[test]
fn time_wait_reacknowledges_a_retransmitted_fin() {
    let now = Instant::now();
    let (mut a, mut b) = open(10, 20, now);
    a.close();
    pump(&mut a, &mut b, now);
    b.close();
    b.transmit(now);
    let fin = b.take_output().remove(0);
    assert!(fin.has(FIN));
    a.on_segment(&fin, now);
    a.transmit(now);
    a.take_output(); // this ACK is "lost"
    assert_eq!(a.state, State::TimeWait);
    a.on_segment(&fin, now + Duration::from_millis(150));
    a.transmit(now);
    let again = a.take_output();
    assert!(
        again.len() == 1 && again[0].ack == fin.seq + 1,
        "FIN is ACKed again"
    );
    // ...and the 2*MSL clock restarted from the second FIN.
    a.on_timer(now + Duration::from_millis(201));
    assert_eq!(a.state, State::TimeWait);
    a.on_timer(now + Duration::from_millis(351));
    assert_eq!(a.state, State::Closed);
}

#[test]
fn rto_follows_rfc6298() {
    let mut t0 = Instant::now();
    let mut a = Tcb::connect(
        Config {
            min_rto: Duration::from_millis(1),
            ..cfg()
        },
        (IA, 1),
        (IB, 2),
        0,
    );
    a.transmit(t0);
    let syn = a.take_output().remove(0);
    assert_eq!(a.rto(), Duration::from_secs(1), "initial RTO");
    let mut b = Tcb::accept(cfg(), (IB, 2), (IA, 1), 500, &syn);
    b.transmit(t0);
    let synack = b.take_output().remove(0);
    // First sample R = 100 ms: SRTT = R, RTTVAR = R/2, RTO = SRTT + 4*RTTVAR = 300 ms.
    t0 += Duration::from_millis(100);
    a.on_segment(&synack, t0);
    assert_eq!(a.rto(), Duration::from_millis(300));
    // Second sample R = 20 ms: RTTVAR = 3/4*50 + 1/4*80 = 57.5, SRTT = 7/8*100 + 1/8*20 = 90,
    // RTO = 90 + 230 = 320 ms.
    a.write(&[0; 10]).unwrap();
    a.transmit(t0);
    let data: Vec<_> = a.take_output();
    for s in &data {
        b.on_segment(s, t0);
    }
    b.transmit(t0);
    let acks = b.take_output();
    let t1 = t0 + Duration::from_millis(20);
    for s in &acks {
        a.on_segment(s, t1);
    }
    assert_eq!(a.rto(), Duration::from_micros(320_000));
}

#[test]
fn timeout_backs_off_and_karn_skips_retransmitted_samples() {
    let t = Instant::now();
    let (mut a, mut b) = open(0, 0, t);
    let base = a.rto();
    a.write(&[7; 100]).unwrap();
    a.transmit(t);
    let first = a.take_output();
    assert_eq!(first.len(), 1);
    let t1 = t + base;
    a.on_timer(t1);
    let resent = a.take_output();
    assert_eq!(resent.len(), 1, "one segment resent");
    assert_eq!(resent[0].seq, first[0].seq);
    assert_eq!(a.rto(), base * 2, "RTO doubled");
    // Its ACK arrives 5 s later. Ambiguous (original or retransmission?), so no sample.
    b.on_segment(&resent[0], t1);
    b.transmit(t1);
    for s in b.take_output() {
        a.on_segment(&s, t1 + Duration::from_secs(5));
    }
    assert!(a.all_acked());
    assert_eq!(
        a.rto(),
        base * 2,
        "a retransmitted segment's ACK must not update the RTT estimate"
    );
}

#[test]
fn three_duplicate_acks_trigger_fast_retransmit() {
    let now = Instant::now();
    let (mut a, mut b) = open(0, 0, now);
    a.write(&vec![1u8; 1460 * 6]).unwrap();
    a.transmit(now);
    let segs = a.take_output();
    assert_eq!(segs.len(), 6);
    // Lose the first; the other five each produce a duplicate ACK.
    // The stack flushes after every incoming segment, so each one gets its own ACK
    // (RFC 5681 4.2: an out-of-order segment SHOULD get an immediate duplicate ACK).
    let mut dups = Vec::new();
    for s in &segs[1..] {
        b.on_segment(s, now);
        b.transmit(now);
        dups.extend(b.take_output());
    }
    assert_eq!(dups.len(), 5);
    assert!(dups.iter().all(|d| d.ack == segs[0].seq));
    for d in &dups {
        a.on_segment(d, now);
    }
    assert_eq!(a.stats.fast_retransmits, 1);
    let out = a.take_output();
    assert_eq!(
        out[0].seq, segs[0].seq,
        "the missing segment is resent before any timeout"
    );
    b.on_segment(&out[0], now);
    assert_eq!(
        b.readable(),
        1460 * 6,
        "the gap filled and the buffered segments joined it"
    );
}

#[test]
fn mss_defaults_to_536_without_the_option() {
    let now = Instant::now();
    let syn = Segment {
        src_port: 1,
        dst_port: 2,
        seq: 0,
        flags: SYN,
        window: 65535,
        ..Default::default()
    };
    let mut b = Tcb::accept(cfg(), (IB, 2), (IA, 1), 0, &syn);
    assert_eq!(b.snd_mss(), 536);
    b.transmit(now);
    let synack = b.take_output().remove(0);
    assert_eq!(synack.mss, Some(1460), "but we still announce ours");
}

#[test]
fn reset_for_unknown_segments_follows_the_rfc() {
    let syn = Segment {
        src_port: 1,
        dst_port: 2,
        seq: 100,
        flags: SYN,
        ..Default::default()
    };
    let r = tcb::reset_for(&syn).unwrap();
    assert_eq!((r.seq, r.ack, r.flags), (0, 101, RST | ACK));
    let ack = Segment {
        src_port: 1,
        dst_port: 2,
        seq: 100,
        ack: 777,
        flags: ACK,
        payload: vec![1, 2],
        ..Default::default()
    };
    let r = tcb::reset_for(&ack).unwrap();
    assert_eq!((r.seq, r.flags), (777, RST));
    assert!(tcb::reset_for(&Segment {
        flags: RST,
        ..Default::default()
    })
    .is_none());
}

#[test]
fn a_reordered_older_ack_cannot_shrink_the_send_window() {
    let now = Instant::now();
    let (mut a, mut b) = open(0, 0, now);
    a.write(&[5; 2000]).unwrap();
    a.transmit(now);
    let segs = a.take_output();
    for s in &segs {
        b.on_segment(s, now);
    }
    let (b_una, _, _, _) = b.seq_state();
    let (a_una, _, _, _) = a.seq_state();
    // Two ACKs from B with the same sequence number: an older one (acks 1000, window 0)
    // and a newer one (acks 2000, window 65535). The network delivers them out of order.
    let newer = Segment {
        src_port: 80,
        dst_port: 40000,
        seq: b_una,
        ack: a_una + 2000,
        flags: ACK,
        window: 65535,
        ..Default::default()
    };
    let older = Segment {
        ack: a_una + 1000,
        window: 0,
        ..newer.clone()
    };
    a.on_segment(&newer, now);
    a.on_segment(&older, now);
    // RFC 9293 3.10.7.4: SND.WL2 =< SEG.ACK fails for the older one, so the window stays open.
    a.write(&[6; 100]).unwrap();
    a.transmit(now);
    let out = a.take_output();
    assert!(
        out.iter().any(|s| s.payload.len() == 100),
        "new data must go out: the stale zero window was ignored"
    );
}

#[test]
fn data_beyond_the_receive_window_is_trimmed() {
    let now = Instant::now();
    let (_a, mut b) = open(0, 0, now);
    let (_, _, _, rcv_nxt) = b.seq_state();
    // A misbehaving sender overshoots our 65535-byte window by 4465 bytes.
    let big = Segment {
        src_port: 40000,
        dst_port: 80,
        seq: rcv_nxt,
        ack: b.seq_state().0,
        flags: ACK,
        payload: vec![9; 70_000],
        ..Default::default()
    };
    b.on_segment(&big, now);
    assert_eq!(
        b.readable(),
        65535,
        "only what fits in the window is accepted"
    );
    b.transmit(now);
    let ack = b.take_output().remove(0);
    assert_eq!(ack.ack, rcv_nxt.wrapping_add(65535));
    assert_eq!(ack.window, 0);
}

#[test]
fn newreno_partial_ack_resends_the_second_hole_without_a_timeout() {
    let now = Instant::now();
    let (mut a, mut b) = open(0, 0, now);
    a.write(&vec![3u8; 1460 * 8]).unwrap();
    a.transmit(now);
    let segs = a.take_output();
    assert_eq!(segs.len(), 8);
    // Segments 0 and 4 are lost. Each later arrival makes B send a duplicate ACK.
    for (i, s) in segs.iter().enumerate() {
        if i == 0 || i == 4 {
            continue;
        }
        b.on_segment(s, now);
        b.transmit(now);
        for ack in b.take_output() {
            a.on_segment(&ack, now);
        }
    }
    assert_eq!(a.stats.fast_retransmits, 1);
    let resent = a.take_output();
    assert_eq!(resent[0].seq, segs[0].seq);
    // The resent segment 0 fills the first hole; B's ACK stops at segment 4 (partial ACK).
    b.on_segment(&resent[0], now);
    b.transmit(now);
    for ack in b.take_output() {
        assert_eq!(ack.ack, segs[4].seq);
        a.on_segment(&ack, now);
    }
    assert_eq!(a.stats.partial_ack_retransmits, 1);
    let resent = a.take_output();
    assert_eq!(resent[0].seq, segs[4].seq, "second hole resent at once");
    b.on_segment(&resent[0], now);
    assert_eq!(b.readable(), 1460 * 8);
    assert_eq!(a.stats.retransmit_timeouts, 0);
}
