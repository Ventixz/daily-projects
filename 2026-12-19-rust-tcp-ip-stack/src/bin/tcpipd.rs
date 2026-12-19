//! Runs the stack on a TAP device with an echo server on port 7 and HTTP on port 80.
//!
//!     sudo tcpipd [ifname] [host-ip] [stack-ip]      (defaults: tap0 10.0.0.1 10.0.0.2)
//!
//! Then, from the host: `ping 10.0.0.2`, `nc 10.0.0.2 7`, `curl http://10.0.0.2/`.

use std::net::Ipv4Addr;
use std::time::Instant;
use tcpip::apps::{Echo, Http};
use tcpip::tap::{Driver, Tap};
use tcpip::{stack, tcb, Stack};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ifname = args.get(1).map(String::as_str).unwrap_or("tap0");
    let host_ip: Ipv4Addr = args
        .get(2)
        .map(|s| s.parse().expect("host ip"))
        .unwrap_or(Ipv4Addr::new(10, 0, 0, 1));
    let ip: Ipv4Addr = args
        .get(3)
        .map(|s| s.parse().expect("stack ip"))
        .unwrap_or(Ipv4Addr::new(10, 0, 0, 2));

    let mut tap = Tap::open(ifname).unwrap_or_else(|e| {
        eprintln!("cannot open TAP {ifname}: {e} (needs root or CAP_NET_ADMIN, and /dev/net/tun)");
        std::process::exit(1);
    });
    tap.configure_host(host_ip, 24)
        .expect("configure host side");
    let cfg = stack::Config {
        mac: [0x02, 0x00, 0x5e, 0x00, 0x00, 0x02],
        ip,
        prefix_len: 24,
        gateway: None,
        tcp: tcb::Config::default(),
        backlog: 64,
    };
    let mut stack = Stack::new(cfg, Instant::now());
    let mut echo = Echo::new(&mut stack, 7);
    let mut http = Http::new(&mut stack, 80);
    eprintln!(
        "{}: host {host_ip}, stack {ip}; echo on :7, http on :80",
        tap.name
    );
    Driver::default()
        .run(&mut tap, &mut stack, |s, now| {
            echo.poll(s, now);
            http.poll(s, now);
            true
        })
        .expect("TAP I/O");
}
