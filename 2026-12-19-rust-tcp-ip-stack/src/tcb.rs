//! One TCP connection: the Transmission Control Block and its state machine.
//!
//! The TCB never touches the network or the clock itself. Segments come in through
//! [`Tcb::on_segment`], time comes in as `now`, and segments to send pile up in
//! `out` for the stack to wrap in IP and Ethernet. That keeps every rule here testable
//! with a fake clock.
//!
//! Section references are to RFC 9293 (TCP), RFC 6298 (retransmission timer),
//! RFC 5681 (congestion control) and RFC 5961 (blind-attack defences).

use crate::tcp::{gt, in_window, le, lt, Segment, ACK, FIN, PSH, RST, SYN};
use std::collections::{BTreeMap, VecDeque};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    SynSent,
    SynReceived,
    Established,
    FinWait1,
    FinWait2,
    CloseWait,
    Closing,
    LastAck,
    TimeWait,
    Closed,
}

/// Why a connection ended abnormally.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    /// RST in answer to our SYN: nothing listening.
    Refused,
    /// The peer reset an open connection.
    Reset,
    /// Retransmissions ran out.
    TimedOut,
}

#[derive(Debug, Clone)]
pub struct Config {
    /// The MSS we announce and the largest segment we send.
    pub mss: u16,
    pub recv_buf: usize,
    pub send_buf: usize,
    pub initial_rto: Duration,
    /// RFC 6298 says 1 s. Linux uses 200 ms, and on a TAP link the RTT is microseconds.
    pub min_rto: Duration,
    pub max_rto: Duration,
    /// Retransmissions of one segment before giving up.
    pub max_retries: u32,
    /// Maximum segment lifetime. TIME-WAIT lasts twice this.
    pub msl: Duration,
    /// How long to wait in FIN-WAIT-2 for a peer that never closes. RFC 9293 has no
    /// limit; without one, such a connection is never freed. Linux: tcp_fin_timeout, 60 s.
    pub fin_wait2_timeout: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mss: 1460,
            recv_buf: 65535,
            send_buf: 256 * 1024,
            initial_rto: Duration::from_secs(1),
            min_rto: Duration::from_millis(200),
            max_rto: Duration::from_secs(60),
            max_retries: 8,
            msl: Duration::from_secs(30),
            fin_wait2_timeout: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub segments_sent: u64,
    pub retransmit_timeouts: u64,
    pub fast_retransmits: u64,
    pub out_of_order: u64,
    pub unacceptable: u64,
    pub challenge_acks: u64,
    /// NewReno (RFC 6582): resends on a partial ACK during fast recovery.
    pub partial_ack_retransmits: u64,
}

pub struct Tcb {
    pub state: State,
    pub local: (Ipv4Addr, u16),
    pub remote: (Ipv4Addr, u16),
    pub error: Option<Error>,
    pub stats: Stats,
    cfg: Config,

    // Send side. send_buf holds every byte from snd_una on: sent-but-unacked, then unsent.
    iss: u32,
    snd_una: u32,
    snd_nxt: u32,
    /// Highest sequence number ever sent. After a timeout snd_nxt goes back to snd_una,
    /// but an ACK up to snd_max is still for data we really sent.
    snd_max: u32,
    snd_wnd: u32,
    snd_wl1: u32,
    snd_wl2: u32,
    snd_mss: usize,
    syn_acked: bool,
    send_buf: VecDeque<u8>,
    /// The application has closed: send FIN once the buffer drains.
    fin_queued: bool,
    /// Sequence number our FIN occupies, once it has one.
    fin_seq: Option<u32>,
    /// The FIN went out in the current pass. Cleared by go-back-N so it is resent.
    fin_in_flight: bool,

    // Receive side.
    irs: u32,
    rcv_nxt: u32,
    /// Bytes delivered in order so far: the stream offset of rcv_nxt. Out-of-order
    /// pieces are keyed by stream offset, which never wraps.
    rcv_off: u64,
    recv_buf: VecDeque<u8>,
    ooo: BTreeMap<u64, Vec<u8>>,
    peer_fin: bool,
    last_adv_wnd: u32,
    ack_now: bool,

    // Timers.
    srtt: Option<Duration>,
    rttvar: Duration,
    rto: Duration,
    /// One segment timed at a time (seq just past it, when it left). Karn's rule:
    /// cleared on any retransmission, so a retransmitted segment is never timed.
    timing: Option<(u32, Instant)>,
    rtx_at: Option<Instant>,
    retries: u32,
    /// End of TIME-WAIT, or the FIN-WAIT-2 timeout: when it passes, the TCB is CLOSED.
    time_wait_until: Option<Instant>,

    // Congestion control (RFC 5681, without fast-recovery window inflation).
    cwnd: usize,
    ssthresh: usize,
    dup_acks: u32,
    /// In fast recovery until snd_una reaches this (RFC 6582's "recover").
    recover: Option<u32>,

    out: Vec<Segment>,
}

impl Tcb {
    fn new(
        cfg: Config,
        local: (Ipv4Addr, u16),
        remote: (Ipv4Addr, u16),
        iss: u32,
        state: State,
    ) -> Tcb {
        let mss = cfg.mss as usize;
        Tcb {
            state,
            local,
            remote,
            error: None,
            stats: Stats::default(),
            iss,
            snd_una: iss,
            snd_nxt: iss,
            snd_max: iss,
            snd_wnd: 0,
            snd_wl1: 0,
            snd_wl2: 0,
            snd_mss: 536,
            syn_acked: false,
            send_buf: VecDeque::new(),
            fin_queued: false,
            fin_seq: None,
            fin_in_flight: false,
            irs: 0,
            rcv_nxt: 0,
            rcv_off: 0,
            recv_buf: VecDeque::new(),
            ooo: BTreeMap::new(),
            peer_fin: false,
            last_adv_wnd: 0,
            ack_now: false,
            srtt: None,
            rttvar: Duration::ZERO,
            rto: cfg.initial_rto,
            timing: None,
            rtx_at: None,
            retries: 0,
            time_wait_until: None,
            cwnd: 10 * mss, // RFC 6928 initial window
            ssthresh: usize::MAX,
            dup_acks: 0,
            recover: None,
            out: Vec::new(),
            cfg,
        }
    }

    /// Active open: the SYN goes out on the next `transmit`.
    pub fn connect(cfg: Config, local: (Ipv4Addr, u16), remote: (Ipv4Addr, u16), iss: u32) -> Tcb {
        Tcb::new(cfg, local, remote, iss, State::SynSent)
    }

    /// Passive open: a listener got `syn`. The SYN-ACK goes out on the next `transmit`.
    pub fn accept(
        cfg: Config,
        local: (Ipv4Addr, u16),
        remote: (Ipv4Addr, u16),
        iss: u32,
        syn: &Segment,
    ) -> Tcb {
        let mut t = Tcb::new(cfg, local, remote, iss, State::SynReceived);
        t.irs = syn.seq;
        t.rcv_nxt = syn.seq.wrapping_add(1);
        t.snd_wnd = syn.window as u32;
        t.snd_wl1 = syn.seq;
        t.snd_wl2 = iss;
        t.snd_mss = t.peer_mss(syn);
        t
    }

    /// RFC 9293 3.7.1: without the option, assume 536.
    fn peer_mss(&self, syn: &Segment) -> usize {
        (syn.mss.unwrap_or(536) as usize)
            .min(self.cfg.mss as usize)
            .max(64)
    }

    // ---- application side ----

    /// Queues data. Returns how much fit in the send buffer.
    pub fn write(&mut self, data: &[u8]) -> Result<usize, &'static str> {
        match self.state {
            State::SynSent | State::SynReceived | State::Established | State::CloseWait
                if !self.fin_queued => {}
            _ => return Err("connection closing"),
        }
        let n = data.len().min(self.cfg.send_buf - self.send_buf.len());
        self.send_buf.extend(&data[..n]);
        Ok(n)
    }

    pub fn read(&mut self, buf: &mut [u8]) -> usize {
        let n = buf.len().min(self.recv_buf.len());
        for (dst, src) in buf.iter_mut().zip(self.recv_buf.drain(..n)) {
            *dst = src;
        }
        // Receiver-side silly window avoidance (RFC 9293 3.8.6.2.2): announce a reopened
        // window only once it has grown by a full segment or half the buffer.
        let wnd = self.rcv_wnd();
        let step = (self.cfg.mss as u32).min(self.cfg.recv_buf as u32 / 2);
        if n > 0 && wnd >= self.last_adv_wnd + step && self.state_can_receive() {
            self.ack_now = true;
        }
        n
    }

    pub fn readable(&self) -> usize {
        self.recv_buf.len()
    }

    /// The peer has sent FIN and every byte before it has been read.
    pub fn at_eof(&self) -> bool {
        self.peer_fin && self.recv_buf.is_empty()
    }

    pub fn send_space(&self) -> usize {
        self.cfg.send_buf - self.send_buf.len()
    }

    /// Everything written has been acknowledged.
    pub fn all_acked(&self) -> bool {
        self.send_buf.is_empty() && self.snd_una == self.snd_max
    }

    pub fn close(&mut self) {
        match self.state {
            // Nothing queued: just forget it. Otherwise (3.10.4) the FIN waits for the
            // handshake to finish, behind the data.
            State::SynSent if self.send_buf.is_empty() => self.enter_closed(None),
            State::SynSent | State::SynReceived => self.fin_queued = true,
            State::Established => {
                self.fin_queued = true;
                self.state = State::FinWait1;
            }
            State::CloseWait => {
                self.fin_queued = true;
                self.state = State::LastAck;
            }
            _ => {}
        }
    }

    /// Drops the connection and tells the peer with RST.
    pub fn abort(&mut self) {
        if !matches!(self.state, State::SynSent | State::Closed | State::TimeWait) {
            self.push_rst(self.snd_nxt);
        }
        self.enter_closed(None);
    }

    pub fn take_output(&mut self) -> Vec<Segment> {
        std::mem::take(&mut self.out)
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.time_wait_until.or(self.rtx_at)
    }

    pub fn rto(&self) -> Duration {
        self.rto
    }

    pub fn snd_mss(&self) -> usize {
        self.snd_mss
    }

    // ---- segment arrival (RFC 9293 3.10.7) ----

    pub fn on_segment(&mut self, seg: &Segment, now: Instant) {
        match self.state {
            State::Closed => return,
            State::SynSent => return self.on_segment_syn_sent(seg, now),
            _ => {}
        }

        // The peer didn't hear our SYN-ACK and repeated its SYN: answer it again.
        if self.state == State::SynReceived && seg.has(SYN) && !seg.has(ACK) && seg.seq == self.irs
        {
            self.snd_nxt = self.snd_una;
            return;
        }

        // First: is the segment inside the receive window at all?
        if !self.acceptable(seg) {
            self.stats.unacceptable += 1;
            if !seg.has(RST) {
                self.ack_now = true;
                if self.state == State::TimeWait && seg.has(FIN) {
                    self.time_wait_until = Some(now + 2 * self.cfg.msl);
                }
            }
            return;
        }

        // Second: RST. RFC 5961 3.2: only an exact match on rcv_nxt resets. Anything else
        // in the window gets a challenge ACK, so a blind attacker has to guess exactly.
        if seg.has(RST) {
            if seg.seq == self.rcv_nxt {
                let err = match self.state {
                    State::SynReceived | State::Closing | State::LastAck | State::TimeWait => None,
                    _ => Some(Error::Reset),
                };
                self.enter_closed(err);
            } else {
                self.challenge_ack();
            }
            return;
        }

        // Fourth: a SYN on a synchronized connection. RFC 5961 4.2: challenge ACK, not RST.
        if seg.has(SYN) {
            self.challenge_ack();
            return;
        }

        // Fifth: the ACK field.
        if !seg.has(ACK) {
            return;
        }
        if self.state == State::SynReceived {
            if gt(seg.ack, self.snd_una) && le(seg.ack, self.snd_max) {
                self.become_established();
            } else {
                self.push_rst(seg.ack);
                return;
            }
        }
        if !self.process_ack(seg, now) {
            return;
        }
        if self.fin_acked() {
            match self.state {
                State::FinWait1 => {
                    self.state = State::FinWait2;
                    self.time_wait_until = Some(now + self.cfg.fin_wait2_timeout);
                }
                State::Closing => self.enter_time_wait(now),
                State::LastAck => {
                    self.enter_closed(None);
                    return;
                }
                _ => {}
            }
        }

        // Seventh: the data.
        if !seg.payload.is_empty() && self.state_can_receive() {
            self.receive_data(seg.seq, &seg.payload);
        }

        // Eighth: FIN, only once every byte before it is in.
        if seg.has(FIN) {
            let fin_seq = seg.seq.wrapping_add(seg.payload.len() as u32);
            if fin_seq == self.rcv_nxt && !self.peer_fin {
                self.peer_fin = true;
                self.rcv_nxt = self.rcv_nxt.wrapping_add(1);
                self.ack_now = true;
                match self.state {
                    State::Established => self.state = State::CloseWait,
                    State::FinWait1 => self.state = State::Closing,
                    State::FinWait2 => self.enter_time_wait(now),
                    _ => {}
                }
            }
        }
    }

    fn on_segment_syn_sent(&mut self, seg: &Segment, now: Instant) {
        let has_ack = seg.has(ACK);
        if has_ack && (le(seg.ack, self.iss) || gt(seg.ack, self.snd_max)) {
            if !seg.has(RST) {
                self.push_rst(seg.ack);
            }
            return;
        }
        if seg.has(RST) {
            // Only believe a RST that acknowledges our SYN.
            if has_ack {
                self.enter_closed(Some(Error::Refused));
            }
            return;
        }
        if !seg.has(SYN) {
            return;
        }
        self.irs = seg.seq;
        self.rcv_nxt = seg.seq.wrapping_add(1);
        self.snd_mss = self.peer_mss(seg);
        if has_ack {
            self.snd_una = seg.ack;
            self.syn_acked = true;
            self.sample_rtt(seg.ack, now);
            self.retries = 0;
            self.rtx_at = None;
            self.snd_wnd = seg.window as u32;
            self.snd_wl1 = seg.seq;
            self.snd_wl2 = seg.ack;
            self.become_established();
            self.ack_now = true;
        } else {
            // Simultaneous open: both sides sent SYN. Resend ours, now as SYN-ACK.
            self.snd_wl1 = seg.seq;
            self.state = State::SynReceived;
            self.snd_nxt = self.snd_una;
        }
    }

    /// The four cases of RFC 9293 3.10.7.4.
    fn acceptable(&self, seg: &Segment) -> bool {
        let wnd = self.rcv_wnd();
        let len = seg.seq_len();
        match (len, wnd) {
            (0, 0) => seg.seq == self.rcv_nxt,
            (0, _) => in_window(seg.seq, self.rcv_nxt, wnd),
            (_, 0) => false,
            _ => {
                in_window(seg.seq, self.rcv_nxt, wnd)
                    || in_window(seg.seq.wrapping_add(len - 1), self.rcv_nxt, wnd)
            }
        }
    }

    /// Returns false if the segment should be dropped.
    fn process_ack(&mut self, seg: &Segment, now: Instant) -> bool {
        if gt(seg.ack, self.snd_max) {
            // Acknowledges something never sent.
            self.ack_now = true;
            return false;
        }
        let window_before = self.snd_wnd;
        if gt(seg.ack, self.snd_una) {
            let mut bytes = seg.ack.wrapping_sub(self.snd_una) as usize;
            if !self.syn_acked {
                self.syn_acked = true;
                bytes -= 1;
            }
            if self.fin_seq.map(|f| f.wrapping_add(1)) == Some(seg.ack) {
                bytes -= 1;
            }
            let bytes = bytes.min(self.send_buf.len());
            self.send_buf.drain(..bytes);
            self.snd_una = seg.ack;
            if lt(self.snd_nxt, self.snd_una) {
                // After go-back-N the peer may acknowledge data we haven't resent yet.
                self.snd_nxt = self.snd_una;
                if self.fin_acked() {
                    self.fin_in_flight = true;
                }
            }
            self.sample_rtt(seg.ack, now);
            self.retries = 0;
            self.dup_acks = 0;
            let mss = self.snd_mss;
            let partial = match self.recover {
                // A partial ACK: the retransmission filled one hole and the ACK stops at the
                // next one. Resend that now instead of waiting for a timeout.
                Some(recover) if lt(seg.ack, recover) => true,
                _ => {
                    self.recover = None; // everything sent before the loss is acknowledged
                    false
                }
            };
            if partial {
                self.stats.partial_ack_retransmits += 1;
                self.retransmit_head();
                self.rtx_at = Some(now + self.rto);
            } else {
                if self.cwnd < self.ssthresh {
                    self.cwnd += bytes.min(mss); // slow start
                } else {
                    self.cwnd += (mss * mss / self.cwnd).max(1); // congestion avoidance
                }
                self.rtx_at = if self.snd_una == self.snd_max {
                    None
                } else {
                    Some(now + self.rto)
                };
            }
        } else if seg.ack == self.snd_una {
            let outstanding = self.snd_max != self.snd_una;
            if outstanding
                && seg.payload.is_empty()
                && !seg.has(FIN)
                && seg.window as u32 == window_before
            {
                self.dup_acks += 1;
                if self.dup_acks == 3 && self.recover.is_none() {
                    self.fast_retransmit(now);
                }
            }
            if self.snd_wnd == 0 {
                // A reply to a zero-window probe: the peer is alive, so keep probing.
                self.retries = 0;
            }
        }
        // Window update, only from a segment at least as new as the last one used (3.10.7.4).
        if lt(self.snd_wl1, seg.seq) || (self.snd_wl1 == seg.seq && le(self.snd_wl2, seg.ack)) {
            self.snd_wnd = seg.window as u32;
            self.snd_wl1 = seg.seq;
            self.snd_wl2 = seg.ack;
        }
        true
    }

    fn receive_data(&mut self, seq: u32, data: &[u8]) {
        self.ack_now = true; // no delayed ACKs: every data segment is acknowledged at once
        let mut seq = seq;
        let mut data = data;
        if lt(seq, self.rcv_nxt) {
            let old = self.rcv_nxt.wrapping_sub(seq) as usize;
            if old >= data.len() {
                return;
            }
            data = &data[old..];
            seq = self.rcv_nxt;
        }
        let wnd = self.rcv_wnd() as usize;
        let off = seq.wrapping_sub(self.rcv_nxt) as usize;
        if off >= wnd {
            return;
        }
        data = &data[..data.len().min(wnd - off)];
        if off > 0 {
            self.stats.out_of_order += 1;
            let key = self.rcv_off + off as u64;
            let e = self.ooo.entry(key).or_default();
            if data.len() > e.len() {
                *e = data.to_vec();
            }
            return;
        }
        self.deliver(data);
        // Pull in whatever the gap was holding back.
        while let Some((&key, _)) = self.ooo.first_key_value() {
            if key > self.rcv_off {
                break;
            }
            let piece = self.ooo.remove(&key).unwrap();
            let skip = (self.rcv_off - key) as usize;
            if skip < piece.len() {
                self.deliver(&piece[skip..]);
            }
        }
    }

    fn deliver(&mut self, data: &[u8]) {
        self.recv_buf.extend(data);
        self.rcv_nxt = self.rcv_nxt.wrapping_add(data.len() as u32);
        self.rcv_off += data.len() as u64;
    }

    fn rcv_wnd(&self) -> u32 {
        (self.cfg.recv_buf - self.recv_buf.len()).min(u16::MAX as usize) as u32
    }

    fn state_can_receive(&self) -> bool {
        matches!(
            self.state,
            State::Established | State::FinWait1 | State::FinWait2
        )
    }

    fn fin_acked(&self) -> bool {
        self.fin_seq.map(|f| f.wrapping_add(1)) == Some(self.snd_una)
    }

    fn challenge_ack(&mut self) {
        self.stats.challenge_acks += 1;
        self.ack_now = true;
    }

    fn become_established(&mut self) {
        self.state = if self.fin_queued {
            State::FinWait1
        } else {
            State::Established
        };
    }

    fn enter_time_wait(&mut self, now: Instant) {
        self.state = State::TimeWait;
        self.rtx_at = None;
        self.time_wait_until = Some(now + 2 * self.cfg.msl);
    }

    fn enter_closed(&mut self, err: Option<Error>) {
        self.state = State::Closed;
        self.error = self.error.or(err);
        self.rtx_at = None;
        self.time_wait_until = None;
    }

    // ---- RTT and the retransmission timer (RFC 6298) ----

    fn sample_rtt(&mut self, ack: u32, now: Instant) {
        let Some((end, sent)) = self.timing else {
            return;
        };
        if lt(ack, end) {
            return;
        }
        self.timing = None;
        let r = now - sent;
        match self.srtt {
            None => {
                self.srtt = Some(r);
                self.rttvar = r / 2;
            }
            Some(srtt) => {
                let diff = srtt.abs_diff(r);
                self.rttvar = self.rttvar * 3 / 4 + diff / 4;
                self.srtt = Some(srtt * 7 / 8 + r / 8);
            }
        }
        let g = Duration::from_millis(1); // clock granularity
        self.rto = (self.srtt.unwrap() + (4 * self.rttvar).max(g))
            .clamp(self.cfg.min_rto, self.cfg.max_rto);
    }

    pub fn on_timer(&mut self, now: Instant) {
        if let Some(t) = self.time_wait_until {
            if now >= t {
                self.enter_closed(None);
            }
            return;
        }
        let Some(t) = self.rtx_at else { return };
        if now < t {
            return;
        }
        if self.syn_acked && self.snd_wnd == 0 && !self.send_buf.is_empty() {
            // Persist timer: the peer's window is shut and we have data. Send one byte
            // past the window so the ACK it provokes can carry the reopened window
            // (3.8.6.1). Replies to probes reset `retries`, so a live peer is probed forever.
            self.retries += 1;
            if self.retries > self.cfg.max_retries {
                self.push_rst(self.snd_nxt);
                self.enter_closed(Some(Error::TimedOut));
                return;
            }
            self.rto = (self.rto * 2).min(self.cfg.max_rto);
            self.rtx_at = Some(now + self.rto);
            self.timing = None;
            let b = self.send_buf[0];
            let seq = self.snd_una;
            self.snd_nxt = seq.wrapping_add(1);
            if gt(self.snd_nxt, self.snd_max) {
                self.snd_max = self.snd_nxt;
            }
            let s = self.seg(seq, ACK, vec![b]);
            self.out.push(s);
            return;
        }
        self.retries += 1;
        if self.retries > self.cfg.max_retries {
            self.push_rst(self.snd_nxt);
            self.enter_closed(Some(Error::TimedOut));
            return;
        }
        self.stats.retransmit_timeouts += 1;
        // Go back N: everything from snd_una is sent again, starting with one segment.
        let flight = self.snd_max.wrapping_sub(self.snd_una) as usize;
        self.ssthresh = (flight / 2).max(2 * self.snd_mss);
        self.cwnd = self.snd_mss;
        self.dup_acks = 0;
        self.recover = None;
        self.snd_nxt = self.snd_una;
        self.fin_in_flight = false;
        self.timing = None;
        self.rto = (self.rto * 2).min(self.cfg.max_rto);
        self.rtx_at = Some(now + self.rto);
        self.transmit(now);
    }

    fn fast_retransmit(&mut self, now: Instant) {
        self.stats.fast_retransmits += 1;
        let flight = self.snd_max.wrapping_sub(self.snd_una) as usize;
        self.ssthresh = (flight / 2).max(2 * self.snd_mss);
        self.cwnd = self.ssthresh;
        self.recover = Some(self.snd_max);
        self.retransmit_head();
        self.rtx_at = Some(now + self.rto);
    }

    /// Resends the first unacknowledged segment, without moving snd_nxt.
    fn retransmit_head(&mut self) {
        self.timing = None; // Karn
        let n = self.send_buf.len().min(self.snd_mss);
        if n > 0 {
            let payload: Vec<u8> = self.send_buf.range(..n).copied().collect();
            let s = self.seg(self.snd_una, ACK, payload);
            self.out.push(s);
        } else if self.fin_seq == Some(self.snd_una) {
            let s = self.seg(self.snd_una, ACK | FIN, vec![]);
            self.out.push(s);
        }
    }

    // ---- output ----

    /// Emits whatever the state, windows and timers allow: SYN, data, FIN, or a bare ACK.
    pub fn transmit(&mut self, now: Instant) {
        match self.state {
            State::SynSent | State::SynReceived => {
                if self.snd_nxt == self.snd_una {
                    let flags = if self.state == State::SynSent {
                        SYN
                    } else {
                        SYN | ACK
                    };
                    let mut s = self.seg(self.iss, flags, vec![]);
                    s.mss = Some(self.cfg.mss);
                    self.out.push(s);
                    self.snd_nxt = self.iss.wrapping_add(1);
                    self.snd_max = self.snd_nxt;
                    if self.timing.is_none() && self.retries == 0 {
                        self.timing = Some((self.snd_nxt, now));
                    }
                    self.rtx_at.get_or_insert(now + self.rto);
                }
            }
            State::Established
            | State::CloseWait
            | State::FinWait1
            | State::Closing
            | State::LastAck => self.send_data(now),
            _ => {}
        }
        if self.ack_now && !matches!(self.state, State::Closed | State::SynSent) {
            let s = self.seg(self.snd_nxt, ACK, vec![]);
            self.out.push(s);
        }
    }

    fn send_data(&mut self, now: Instant) {
        loop {
            if self.fin_in_flight {
                return;
            }
            let in_flight = self.snd_nxt.wrapping_sub(self.snd_una) as usize;
            let avail = self.send_buf.len().saturating_sub(in_flight);
            let wnd = (self.snd_wnd as usize).min(self.cwnd);
            let seq = self.snd_nxt;
            if avail > 0 {
                if in_flight >= wnd {
                    break;
                }
                let n = avail.min(self.snd_mss).min(wnd - in_flight);
                let payload: Vec<u8> = self
                    .send_buf
                    .range(in_flight..in_flight + n)
                    .copied()
                    .collect();
                let mut flags = ACK;
                if n == avail {
                    flags |= PSH;
                    if self.fin_queued {
                        flags |= FIN;
                    }
                }
                self.emit(seq, flags, payload, now);
            } else if self.fin_queued {
                self.emit(seq, ACK | FIN, vec![], now);
            } else {
                break;
            }
        }
        // Data waiting, nothing in flight, window shut: arm the persist timer.
        if self.snd_wnd == 0 && !self.send_buf.is_empty() && self.snd_una == self.snd_max {
            self.rtx_at.get_or_insert(now + self.rto);
        }
    }

    fn emit(&mut self, seq: u32, flags: u8, payload: Vec<u8>, now: Instant) {
        let len = payload.len() as u32 + (flags & FIN != 0) as u32;
        if flags & FIN != 0 {
            self.fin_seq = Some(seq.wrapping_add(payload.len() as u32));
            self.fin_in_flight = true;
        }
        let s = self.seg(seq, flags, payload);
        self.out.push(s);
        self.snd_nxt = seq.wrapping_add(len);
        if gt(self.snd_nxt, self.snd_max) {
            self.snd_max = self.snd_nxt;
            // Time only fresh data (Karn): a resent segment's ACK is ambiguous.
            if self.timing.is_none() {
                self.timing = Some((self.snd_nxt, now));
            }
        }
        self.rtx_at.get_or_insert(now + self.rto);
    }

    fn seg(&mut self, seq: u32, flags: u8, payload: Vec<u8>) -> Segment {
        let wnd = self.rcv_wnd();
        let with_ack = flags & ACK != 0;
        if with_ack {
            self.ack_now = false;
            self.last_adv_wnd = wnd;
        }
        self.stats.segments_sent += 1;
        Segment {
            src_port: self.local.1,
            dst_port: self.remote.1,
            seq,
            ack: if with_ack { self.rcv_nxt } else { 0 },
            flags,
            window: wnd as u16,
            mss: None,
            payload,
        }
    }

    fn push_rst(&mut self, seq: u32) {
        self.stats.segments_sent += 1;
        self.out.push(Segment {
            src_port: self.local.1,
            dst_port: self.remote.1,
            seq,
            flags: RST,
            ..Default::default()
        });
    }

    /// (snd_una, snd_nxt, snd_max, rcv_nxt), for tests.
    #[doc(hidden)]
    pub fn seq_state(&self) -> (u32, u32, u32, u32) {
        (self.snd_una, self.snd_nxt, self.snd_max, self.rcv_nxt)
    }
}

/// Answer to a segment that matches no connection (RFC 9293 3.10.7.1):
/// never answer a RST; otherwise make the RST acceptable to the sender.
pub fn reset_for(seg: &Segment) -> Option<Segment> {
    if seg.has(RST) {
        return None;
    }
    let mut r = Segment {
        src_port: seg.dst_port,
        dst_port: seg.src_port,
        ..Default::default()
    };
    if seg.has(ACK) {
        r.seq = seg.ack;
        r.flags = RST;
    } else {
        r.ack = seg.seq.wrapping_add(seg.seq_len());
        r.flags = RST | ACK;
    }
    Some(r)
}
