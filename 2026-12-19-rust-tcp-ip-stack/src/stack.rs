//! The stack: demultiplexes Ethernet frames to ARP, IPv4, ICMP and TCP, owns the
//! ARP cache and the connection table, and offers a small non-blocking socket API.
//!
//! It does no I/O. Feed it frames with [`Stack::receive`], call [`Stack::poll`] when
//! time passes, and send whatever [`Stack::pop_frame`] returns. The TAP driver and the
//! simulated links in the tests are both just loops around those three calls.

use crate::arp;
use crate::ether::{self, Mac};
use crate::icmp;
use crate::ipv4::{self, PROTO_ICMP, PROTO_TCP};
use crate::tcb::{self, State, Tcb};
use crate::tcp::Segment;
use std::collections::hash_map::RandomState;
use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{BuildHasher, Hasher};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Config {
    pub mac: Mac,
    pub ip: Ipv4Addr,
    pub prefix_len: u8,
    pub gateway: Option<Ipv4Addr>,
    pub tcp: tcb::Config,
    /// Half-open plus not-yet-accepted connections per listener.
    pub backlog: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    WouldBlock,
    BadSocket,
    AddrInUse,
    NotConnected,
    Tcp(tcb::Error),
}

pub type SocketId = usize;

#[derive(Debug, Default, Clone)]
pub struct Stats {
    pub frames_in: u64,
    pub frames_out: u64,
    pub dropped: u64,
    pub arp_replies_sent: u64,
    pub echo_replies_sent: u64,
    pub resets_sent: u64,
    /// Per-connection TCP counters, summed as connections are freed.
    pub tcp_closed: tcb::Stats,
}

struct Socket {
    tcb: Tcb,
    /// Listening port this came from, until it is accepted.
    listener: Option<u16>,
    /// The application has let go of it: remove it once it reaches CLOSED.
    released: bool,
}

struct PendingArp {
    packets: Vec<Vec<u8>>,
    next_request: Instant,
    requests: u32,
}

pub struct Stack {
    pub cfg: Config,
    pub stats: Stats,
    arp_cache: HashMap<Ipv4Addr, Mac>,
    pending: HashMap<Ipv4Addr, PendingArp>,
    sockets: HashMap<SocketId, Socket>,
    by_tuple: HashMap<(u16, Ipv4Addr, u16), SocketId>,
    listeners: HashSet<u16>,
    next_id: SocketId,
    next_port: u16,
    ip_id: u16,
    isn_key: RandomState,
    epoch: Instant,
    out: VecDeque<Vec<u8>>,
}

const ARP_RETRY: Duration = Duration::from_secs(1);
const ARP_MAX_REQUESTS: u32 = 3;
const ARP_QUEUE_PER_HOST: usize = 32;

impl Stack {
    pub fn new(cfg: Config, now: Instant) -> Stack {
        Stack {
            cfg,
            stats: Stats::default(),
            arp_cache: HashMap::new(),
            pending: HashMap::new(),
            sockets: HashMap::new(),
            by_tuple: HashMap::new(),
            listeners: HashSet::new(),
            next_id: 1,
            next_port: 49152,
            ip_id: 1,
            isn_key: RandomState::new(),
            epoch: now,
            out: VecDeque::new(),
        }
    }

    pub fn pop_frame(&mut self) -> Option<Vec<u8>> {
        self.out.pop_front()
    }

    // ---- input ----

    pub fn receive(&mut self, frame: &[u8], now: Instant) {
        self.stats.frames_in += 1;
        let Some(f) = ether::parse(frame) else {
            return self.drop_frame();
        };
        if f.dst != self.cfg.mac && f.dst != ether::BROADCAST {
            return self.drop_frame();
        }
        match f.ethertype {
            ether::ETHERTYPE_ARP => self.on_arp(f.payload, now),
            ether::ETHERTYPE_IPV4 => self.on_ipv4(f.src, f.payload, now),
            _ => self.drop_frame(), // IPv6 and friends: the host sends plenty, we ignore it
        }
    }

    fn drop_frame(&mut self) {
        self.stats.dropped += 1;
    }

    fn on_arp(&mut self, payload: &[u8], now: Instant) {
        let Some(p) = arp::parse(payload) else {
            return self.drop_frame();
        };
        // RFC 826's merge rule: refresh an entry we already have; add one only if the
        // packet is aimed at us.
        let for_us = p.target_ip == self.cfg.ip;
        if self.arp_cache.contains_key(&p.sender_ip) || for_us {
            self.arp_cache.insert(p.sender_ip, p.sender_mac);
            self.flush_pending(p.sender_ip, now);
        }
        if for_us && p.op == arp::OP_REQUEST {
            let reply = arp::Packet {
                op: arp::OP_REPLY,
                sender_mac: self.cfg.mac,
                sender_ip: self.cfg.ip,
                target_mac: p.sender_mac,
                target_ip: p.sender_ip,
            };
            self.stats.arp_replies_sent += 1;
            self.push_frame(ether::build(
                p.sender_mac,
                self.cfg.mac,
                ether::ETHERTYPE_ARP,
                &reply.to_bytes(),
            ));
        }
    }

    fn on_ipv4(&mut self, src_mac: Mac, payload: &[u8], now: Instant) {
        let Ok((h, body)) = ipv4::parse(payload) else {
            return self.drop_frame();
        };
        if h.dst != self.cfg.ip {
            return self.drop_frame(); // we are a host, not a router
        }
        // A packet from a neighbour tells us its MAC; saves an ARP round trip when we answer.
        if self.on_link(h.src) && !self.arp_cache.contains_key(&h.src) {
            self.arp_cache.insert(h.src, src_mac);
        }
        match h.proto {
            PROTO_ICMP => {
                if let Some(reply) = icmp::echo_reply(body) {
                    self.stats.echo_replies_sent += 1;
                    self.send_ip(h.src, PROTO_ICMP, &reply, now);
                }
            }
            PROTO_TCP => match Segment::parse(h.src, h.dst, body) {
                Ok(seg) => self.on_tcp(h.src, seg, now),
                Err(_) => self.drop_frame(),
            },
            _ => self.drop_frame(),
        }
    }

    fn on_tcp(&mut self, src: Ipv4Addr, seg: Segment, now: Instant) {
        if let Some(&id) = self.by_tuple.get(&(seg.dst_port, src, seg.src_port)) {
            let s = self.sockets.get_mut(&id).unwrap();
            s.tcb.on_segment(&seg, now);
            self.flush_socket(id, now);
            return;
        }
        if self.listeners.contains(&seg.dst_port)
            && seg.has(crate::tcp::SYN)
            && !seg.has(crate::tcp::ACK)
            && !seg.has(crate::tcp::RST)
        {
            let queued = self
                .sockets
                .values()
                .filter(|s| s.listener == Some(seg.dst_port))
                .count();
            if queued >= self.cfg.backlog {
                return self.drop_frame(); // full: the peer's SYN retransmission will try again
            }
            let local = (self.cfg.ip, seg.dst_port);
            let remote = (src, seg.src_port);
            let iss = self.isn(local, remote, now);
            let tcb = Tcb::accept(self.cfg.tcp.clone(), local, remote, iss, &seg);
            let id = self.insert_socket(tcb, Some(seg.dst_port));
            self.flush_socket(id, now);
            return;
        }
        // No connection and no listener (or a listener got a non-SYN): reset.
        if let Some(rst) = tcb::reset_for(&seg) {
            self.stats.resets_sent += 1;
            let bytes = rst.build(self.cfg.ip, src);
            self.send_ip(src, PROTO_TCP, &bytes, now);
        }
    }

    /// RFC 6528: a clock that ticks every 4 µs plus a keyed hash of the four-tuple, so
    /// numbers are unpredictable off-path but still increase for a reused tuple.
    fn isn(&self, local: (Ipv4Addr, u16), remote: (Ipv4Addr, u16), now: Instant) -> u32 {
        let mut h = self.isn_key.build_hasher();
        h.write(&local.0.octets());
        h.write_u16(local.1);
        h.write(&remote.0.octets());
        h.write_u16(remote.1);
        let ticks = (now - self.epoch).as_micros() / 4;
        (h.finish() as u32).wrapping_add(ticks as u32)
    }

    // ---- output ----

    fn on_link(&self, ip: Ipv4Addr) -> bool {
        let mask = if self.cfg.prefix_len == 0 {
            0
        } else {
            u32::MAX << (32 - self.cfg.prefix_len)
        };
        u32::from(ip) & mask == u32::from(self.cfg.ip) & mask
    }

    fn send_ip(&mut self, dst: Ipv4Addr, proto: u8, payload: &[u8], now: Instant) {
        let h = ipv4::Header {
            src: self.cfg.ip,
            dst,
            proto,
            ttl: 64,
            id: self.ip_id,
        };
        self.ip_id = self.ip_id.wrapping_add(1);
        let packet = ipv4::build(&h, payload);
        let next_hop = if self.on_link(dst) {
            dst
        } else if let Some(gw) = self.cfg.gateway {
            gw
        } else {
            return self.drop_frame(); // no route
        };
        if let Some(&mac) = self.arp_cache.get(&next_hop) {
            self.push_frame(ether::build(
                mac,
                self.cfg.mac,
                ether::ETHERTYPE_IPV4,
                &packet,
            ));
            return;
        }
        // Unresolved: park the packet and ask. TCP's own retransmission covers anything
        // dropped if the queue overflows or the neighbour never answers.
        let p = self.pending.entry(next_hop).or_insert(PendingArp {
            packets: Vec::new(),
            next_request: now,
            requests: 0,
        });
        if p.packets.len() >= ARP_QUEUE_PER_HOST {
            p.packets.remove(0);
            self.stats.dropped += 1;
        }
        p.packets.push(packet);
        self.service_arp(now);
    }

    fn service_arp(&mut self, now: Instant) {
        let mut requests = Vec::new();
        self.pending.retain(|&ip, p| {
            if now < p.next_request {
                return true;
            }
            if p.requests >= ARP_MAX_REQUESTS {
                return false; // give up on this neighbour for now
            }
            p.requests += 1;
            p.next_request = now + ARP_RETRY;
            requests.push(ip);
            true
        });
        for ip in requests {
            let req = arp::Packet {
                op: arp::OP_REQUEST,
                sender_mac: self.cfg.mac,
                sender_ip: self.cfg.ip,
                target_mac: [0; 6],
                target_ip: ip,
            };
            self.push_frame(ether::build(
                ether::BROADCAST,
                self.cfg.mac,
                ether::ETHERTYPE_ARP,
                &req.to_bytes(),
            ));
        }
    }

    fn flush_pending(&mut self, ip: Ipv4Addr, _now: Instant) {
        let Some(p) = self.pending.remove(&ip) else {
            return;
        };
        let mac = self.arp_cache[&ip];
        for packet in p.packets {
            self.push_frame(ether::build(
                mac,
                self.cfg.mac,
                ether::ETHERTYPE_IPV4,
                &packet,
            ));
        }
    }

    fn push_frame(&mut self, f: Vec<u8>) {
        self.stats.frames_out += 1;
        self.out.push_back(f);
    }

    fn flush_socket(&mut self, id: SocketId, now: Instant) {
        let Some(s) = self.sockets.get_mut(&id) else {
            return;
        };
        s.tcb.transmit(now);
        let segs = s.tcb.take_output();
        let remote = s.tcb.remote.0;
        for seg in segs {
            let bytes = seg.build(self.cfg.ip, remote);
            self.send_ip(remote, PROTO_TCP, &bytes, now);
        }
        self.reap(id);
    }

    /// Forgets a connection once it is CLOSED and nobody can still ask about it.
    fn reap(&mut self, id: SocketId) {
        let s = &self.sockets[&id];
        if s.tcb.state != State::Closed {
            return;
        }
        let (local, remote) = (s.tcb.local, s.tcb.remote);
        self.by_tuple.remove(&(local.1, remote.0, remote.1));
        // An unaccepted connection the peer reset, or one the app released: gone.
        if s.released || s.listener.is_some() {
            let t = &self.sockets.remove(&id).unwrap().tcb.stats;
            let sum = &mut self.stats.tcp_closed;
            sum.segments_sent += t.segments_sent;
            sum.retransmit_timeouts += t.retransmit_timeouts;
            sum.fast_retransmits += t.fast_retransmits;
            sum.out_of_order += t.out_of_order;
            sum.unacceptable += t.unacceptable;
            sum.challenge_acks += t.challenge_acks;
            sum.partial_ack_retransmits += t.partial_ack_retransmits;
        }
    }

    fn insert_socket(&mut self, tcb: Tcb, listener: Option<u16>) -> SocketId {
        let id = self.next_id;
        self.next_id += 1;
        self.by_tuple
            .insert((tcb.local.1, tcb.remote.0, tcb.remote.1), id);
        self.sockets.insert(
            id,
            Socket {
                tcb,
                listener,
                released: false,
            },
        );
        id
    }

    /// Runs timers and sends whatever every connection has ready.
    pub fn poll(&mut self, now: Instant) {
        self.service_arp(now);
        let ids: Vec<SocketId> = self.sockets.keys().copied().collect();
        for id in ids {
            if let Some(s) = self.sockets.get_mut(&id) {
                s.tcb.on_timer(now);
            }
            self.flush_socket(id, now);
        }
    }

    /// The earliest time `poll` has work to do.
    pub fn next_deadline(&self) -> Option<Instant> {
        let tcp = self.sockets.values().filter_map(|s| s.tcb.next_deadline());
        let arp = self.pending.values().map(|p| p.next_request);
        tcp.chain(arp).min()
    }

    // ---- socket API ----

    pub fn listen(&mut self, port: u16) -> Result<(), Error> {
        if !self.listeners.insert(port) {
            return Err(Error::AddrInUse);
        }
        Ok(())
    }

    /// An established connection from `port`'s listener, if one is ready.
    pub fn accept(&mut self, port: u16) -> Option<SocketId> {
        let mut ready: Vec<SocketId> = self
            .sockets
            .iter()
            .filter(|(_, s)| s.listener == Some(port) && s.tcb.state != State::SynReceived)
            .map(|(&id, _)| id)
            .collect();
        ready.sort(); // oldest first
        let id = *ready.first()?;
        self.sockets.get_mut(&id).unwrap().listener = None;
        Some(id)
    }

    pub fn connect(&mut self, ip: Ipv4Addr, port: u16, now: Instant) -> SocketId {
        let local_port = loop {
            let p = self.next_port;
            self.next_port = if p == u16::MAX { 49152 } else { p + 1 };
            if !self.by_tuple.contains_key(&(p, ip, port)) && !self.listeners.contains(&p) {
                break p;
            }
        };
        let local = (self.cfg.ip, local_port);
        let remote = (ip, port);
        let iss = self.isn(local, remote, now);
        let id = self.insert_socket(Tcb::connect(self.cfg.tcp.clone(), local, remote, iss), None);
        self.flush_socket(id, now);
        id
    }

    pub fn send(&mut self, id: SocketId, data: &[u8], now: Instant) -> Result<usize, Error> {
        let s = self.sockets.get_mut(&id).ok_or(Error::BadSocket)?;
        if let Some(e) = s.tcb.error {
            return Err(Error::Tcp(e));
        }
        let n = s.tcb.write(data).map_err(|_| Error::NotConnected)?;
        if n == 0 && !data.is_empty() {
            return Err(Error::WouldBlock);
        }
        self.flush_socket(id, now);
        Ok(n)
    }

    /// Ok(0) means end of stream: the peer closed and everything has been read.
    pub fn recv(&mut self, id: SocketId, buf: &mut [u8], now: Instant) -> Result<usize, Error> {
        let s = self.sockets.get_mut(&id).ok_or(Error::BadSocket)?;
        let n = s.tcb.read(buf);
        if n > 0 {
            self.flush_socket(id, now); // may carry a window update
            return Ok(n);
        }
        if let Some(e) = s.tcb.error {
            return Err(Error::Tcp(e));
        }
        if s.tcb.at_eof() || s.tcb.state == State::Closed {
            return Ok(0);
        }
        Err(Error::WouldBlock)
    }

    /// Graceful close: FIN after the queued data. The socket is freed once fully closed.
    pub fn close(&mut self, id: SocketId, now: Instant) {
        if let Some(s) = self.sockets.get_mut(&id) {
            s.tcb.close();
            s.released = true;
            self.flush_socket(id, now);
        }
    }

    pub fn abort(&mut self, id: SocketId, now: Instant) {
        if let Some(s) = self.sockets.get_mut(&id) {
            s.tcb.abort();
            s.released = true;
            self.flush_socket(id, now);
        }
    }

    pub fn state(&self, id: SocketId) -> Option<State> {
        self.sockets.get(&id).map(|s| s.tcb.state)
    }

    pub fn tcb(&self, id: SocketId) -> Option<&Tcb> {
        self.sockets.get(&id).map(|s| &s.tcb)
    }

    /// Every socket the stack still holds, with its state, oldest first.
    pub fn sockets(&self) -> Vec<(SocketId, State)> {
        let mut v: Vec<_> = self
            .sockets
            .iter()
            .map(|(&id, s)| (id, s.tcb.state))
            .collect();
        v.sort_by_key(|e| e.0);
        v
    }

    pub fn socket_count(&self) -> usize {
        self.sockets.len()
    }

    pub fn arp_lookup(&self, ip: Ipv4Addr) -> Option<Mac> {
        self.arp_cache.get(&ip).copied()
    }
}
