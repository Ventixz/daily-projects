//! A simulated Ethernet segment between two of our stacks, on a fake clock.
#![allow(dead_code)]

use std::net::Ipv4Addr;
use std::time::{Duration, Instant};
use tcpip::{stack, tcb, Stack};

pub const IP_A: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 1);
pub const IP_B: Ipv4Addr = Ipv4Addr::new(10, 9, 0, 2);

pub fn config(mac_last: u8, ip: Ipv4Addr) -> stack::Config {
    stack::Config {
        mac: [2, 0, 0, 0, 0, mac_last],
        ip,
        prefix_len: 24,
        gateway: None,
        tcp: tcb::Config {
            msl: Duration::from_secs(2),
            ..tcb::Config::default()
        },
        backlog: 8,
    }
}

/// xorshift64*: deterministic randomness, so a failing seed can be replayed.
pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
}

#[derive(Clone, Copy, Default)]
pub struct Impairments {
    pub loss: f64,
    pub duplicate: f64,
    /// Chance a frame gets extra delay, which reorders it behind later frames.
    pub reorder: f64,
}

pub struct Net {
    pub a: Stack,
    pub b: Stack,
    pub now: Instant,
    pub latency: Duration,
    pub imp: Impairments,
    pub rng: Rng,
    /// (deliver at, to_b, frame)
    wire: Vec<(Instant, bool, Vec<u8>)>,
    /// Drop everything while true (a cable pulled out).
    pub cut: bool,
    pub frames_carried: u64,
}

impl Net {
    pub fn new(seed: u64, imp: Impairments) -> Net {
        let now = Instant::now();
        Net {
            a: Stack::new(config(1, IP_A), now),
            b: Stack::new(config(2, IP_B), now),
            now,
            latency: Duration::from_millis(5),
            imp,
            rng: Rng(seed | 1),
            wire: Vec::new(),
            cut: false,
            frames_carried: 0,
        }
    }

    fn collect(&mut self) {
        let mut outgoing = Vec::new();
        while let Some(f) = self.a.pop_frame() {
            outgoing.push((true, f));
        }
        while let Some(f) = self.b.pop_frame() {
            outgoing.push((false, f));
        }
        for (to_b, f) in outgoing {
            if self.cut || self.rng.chance(self.imp.loss) {
                continue;
            }
            let mut at = self.now + self.latency;
            if self.rng.chance(self.imp.reorder) {
                at += Duration::from_millis(1 + self.rng.next() % 20);
            }
            if self.rng.chance(self.imp.duplicate) {
                self.wire
                    .push((at + Duration::from_millis(3), to_b, f.clone()));
            }
            self.wire.push((at, to_b, f));
        }
    }

    /// Advances the clock by 1 ms: delivers due frames, runs timers, runs `app`.
    pub fn step(&mut self, app: &mut dyn FnMut(&mut Stack, &mut Stack, Instant)) {
        self.now += Duration::from_millis(1);
        let now = self.now;
        let mut due: Vec<_> = Vec::new();
        self.wire.retain(|(at, to_b, f)| {
            if *at <= now {
                due.push((*at, *to_b, f.clone()));
                false
            } else {
                true
            }
        });
        due.sort_by_key(|d| d.0);
        for (_, to_b, f) in due {
            self.frames_carried += 1;
            if to_b {
                self.b.receive(&f, now);
            } else {
                self.a.receive(&f, now);
            }
        }
        app(&mut self.a, &mut self.b, now);
        self.a.poll(now);
        self.b.poll(now);
        self.collect();
    }

    /// Steps until `f` (run each step as the application) returns true, or panics once
    /// `limit` of simulated time has passed. Returns the elapsed simulated time.
    pub fn run_until(
        &mut self,
        limit: Duration,
        f: &mut dyn FnMut(&mut Stack, &mut Stack, Instant) -> bool,
    ) -> Duration {
        let start = self.now;
        let mut done = false;
        while !done {
            assert!(
                self.now - start < limit,
                "simulation did not finish within {limit:?}"
            );
            self.step(&mut |a, b, now| done = f(a, b, now));
        }
        self.now - start
    }
}

pub fn pattern(n: usize, salt: u8) -> Vec<u8> {
    (0..n).map(|i| ((i * 31 + i / 251) as u8) ^ salt).collect()
}
