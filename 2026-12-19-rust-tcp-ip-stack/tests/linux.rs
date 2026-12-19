//! The real test: our stack on a TAP device, the Linux kernel's TCP/IP on the other side.
//! Linux is the reference implementation we have to interoperate with.
//!
//! Needs root (CAP_NET_ADMIN) and /dev/net/tun; each test prints SKIP and passes otherwise.
//! Each test gets its own interface and /24, so they run in parallel.

use std::ffi::c_int;
use std::io::{ErrorKind, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use tcpip::apps::{Echo, Http};
use tcpip::tap::{Driver, Tap};
use tcpip::{stack, tcb, Stack, State};

struct Lab {
    host: Ipv4Addr,
    ip: Ipv4Addr,
    /// 0 run, 1 stop now, 2 stop once every connection is closed and freed.
    stop: Arc<AtomicU8>,
    n: u8,
    started: Instant,
    thread: Option<thread::JoinHandle<Stack>>,
}

impl Lab {
    /// Starts the stack on interface `tcpipN` with subnet 10.200.N.0/24. `app` runs on
    /// the stack thread every loop iteration. `lossy` drops every k-th frame each way.
    fn start(
        n: u8,
        lossy: Option<u64>,
        app: impl FnMut(&mut Stack, Instant) + Send + 'static,
        setup: impl FnOnce(&mut Stack) + Send + 'static,
    ) -> Option<Lab> {
        // Skip only when TAP is unavailable here (no /dev/net/tun, not root). Any other
        // error, such as the interface being busy, is a real failure.
        let mut tap = match Tap::open(&format!("tcpip{n}")) {
            Ok(t) => t,
            Err(e)
                if e.kind() == ErrorKind::NotFound || e.kind() == ErrorKind::PermissionDenied =>
            {
                eprintln!("SKIP: no TAP device ({e}); run as root with /dev/net/tun");
                return None;
            }
            Err(e) => panic!("cannot open TAP tcpip{n}: {e}"),
        };
        let host = Ipv4Addr::new(10, 200, n, 1);
        let ip = Ipv4Addr::new(10, 200, n, 2);
        tap.configure_host(host, 24)
            .expect("configure host side of TAP");
        let stop = Arc::new(AtomicU8::new(0));
        let stop2 = stop.clone();
        let thread = thread::spawn(move || {
            let cfg = stack::Config {
                mac: [0x02, 0, 0x5e, 0, n, 2],
                ip,
                prefix_len: 24,
                gateway: None,
                tcp: tcb::Config {
                    msl: Duration::from_millis(500),
                    ..tcb::Config::default()
                },
                backlog: 64,
            };
            let mut s = Stack::new(cfg, Instant::now());
            setup(&mut s);
            let mut app = app;
            let mut idle_deadline: Option<Instant> = None;
            let (c_in, c_out) = (AtomicU64::new(0), AtomicU64::new(0));
            let mut driver = Driver::default();
            if let Some(k) = lossy {
                // Never drop ARP: losing it only adds seconds of ARP retry, not TCP work.
                let is_ip = |f: &[u8]| f.len() > 13 && f[12..14] == [0x08, 0x00];
                driver.drop_in = Box::new(move |f| {
                    is_ip(f) && c_in.fetch_add(1, Ordering::Relaxed) % k == k - 1
                });
                driver.drop_out = Box::new(move |f| {
                    is_ip(f) && c_out.fetch_add(1, Ordering::Relaxed) % k == k - 1
                });
            }
            driver
                .run(&mut tap, &mut s, |s, now| {
                    app(s, now);
                    match stop2.load(Ordering::Relaxed) {
                        0 => true,
                        2 => {
                            // Every connection must finish closing, and soon. 30 s covers
                            // TIME-WAIT (1 s here) plus several lost-FIN retransmissions.
                            let deadline =
                                *idle_deadline.get_or_insert(now + Duration::from_secs(30));
                            assert!(
                                now < deadline,
                                "connections never finished closing: {:?}",
                                s.sockets()
                            );
                            s.socket_count() > 0
                        }
                        _ => false,
                    }
                })
                .expect("TAP I/O");
            s
        });
        Some(Lab {
            host,
            ip,
            stop,
            n,
            started: Instant::now(),
            thread: Some(thread),
        })
    }

    fn addr(&self, port: u16) -> SocketAddr {
        SocketAddr::from((self.ip, port))
    }

    /// Stops the stack once its connections have all closed (FIN handshakes, TIME-WAIT
    /// and lost final ACKs included) and returns it for inspection.
    fn finish(mut self) -> Stack {
        self.stop.store(2, Ordering::Relaxed);
        let s = self
            .thread
            .take()
            .unwrap()
            .join()
            .expect("stack thread panicked");
        eprintln!(
            "[tcpip{}] finished after {:?}",
            self.n,
            self.started.elapsed()
        );
        s
    }
}

impl Drop for Lab {
    fn drop(&mut self) {
        self.stop.store(1, Ordering::Relaxed);
    }
}

fn echo_lab(n: u8, lossy: Option<u64>) -> Option<Lab> {
    let echo: Arc<Mutex<Option<Echo>>> = Arc::new(Mutex::new(None));
    let e2 = echo.clone();
    Lab::start(
        n,
        lossy,
        move |s, now| e2.lock().unwrap().as_mut().unwrap().poll(s, now),
        move |s| *echo.lock().unwrap() = Some(Echo::new(s, 7)),
    )
}

fn pattern(len: usize, salt: u8) -> Vec<u8> {
    (0..len)
        .map(|i| ((i * 131 + i / 977) as u8) ^ salt)
        .collect()
}

/// Writes `data` from one thread while reading the echo on another, as a real client must:
/// writing everything first would deadlock once both directions' buffers are full.
fn echo_round_trip(addr: SocketAddr, data: Vec<u8>) -> Vec<u8> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(5)).expect("connect");
    s.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
    let mut w = s.try_clone().unwrap();
    let writer = thread::spawn(move || {
        for chunk in data.chunks(10_007) {
            w.write_all(chunk).unwrap();
        }
        w.shutdown(Shutdown::Write).unwrap();
    });
    let mut back = Vec::new();
    s.read_to_end(&mut back)
        .expect("read echo until the stack's FIN");
    writer.join().unwrap();
    back
}

#[test]
fn ping_gets_echo_replies() {
    let Some(lab) = Lab::start(1, None, |_, _| {}, |_| {}) else {
        return;
    };
    let rtts = ping(lab.ip, 5);
    assert_eq!(rtts.len(), 5, "all 5 echo requests answered");
    let s = lab.finish();
    assert_eq!(s.stats.echo_replies_sent, 5);
    assert!(
        s.stats.arp_replies_sent >= 1,
        "Linux had to ARP for us first"
    );
}

#[test]
fn echo_one_megabyte_through_linux() {
    let Some(lab) = echo_lab(2, None) else { return };
    let data = pattern(1 << 20, 0x3c);
    let t = Instant::now();
    let back = echo_round_trip(lab.addr(7), data.clone());
    let took = t.elapsed();
    assert!(
        back == data,
        "echo differs ({} of {} bytes)",
        back.len(),
        data.len()
    );
    eprintln!("1 MiB echoed in {took:?}");
    let s = lab.finish();
    assert_eq!(
        s.stats.tcp_closed.retransmit_timeouts, 0,
        "a clean link needs no timeouts"
    );
    assert_eq!(
        s.socket_count(),
        0,
        "echo connection fully closed and reaped"
    );
}

#[test]
fn closed_port_refuses_linux() {
    let Some(lab) = Lab::start(3, None, |_, _| {}, |_| {}) else {
        return;
    };
    let e = TcpStream::connect_timeout(&lab.addr(9999), Duration::from_secs(5)).unwrap_err();
    assert_eq!(e.kind(), ErrorKind::ConnectionRefused, "{e}");
    assert!(lab.finish().stats.resets_sent >= 1);
}

/// The stack connects out to a Linux listener, uploads, closes, and reads the reply.
fn active_open(n: u8, lossy: Option<u64>) -> Stack {
    // Bind before starting the stack: Linux owns 10.200.4.1 only once the TAP is up,
    // so bind to 0.0.0.0 and let the TAP route decide.
    let listener = TcpListener::bind("0.0.0.0:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let upload = pattern(300_000, 0x11);
    let up2 = upload.clone();
    type Outcome = Arc<Mutex<Option<(Vec<u8>, State)>>>;
    let result: Outcome = Arc::new(Mutex::new(None));
    let r2 = result.clone();
    let mut sock = None;
    let mut sent = 0;
    let mut reply = Vec::new();
    let mut closed = false;
    let Some(lab) = Lab::start(
        n,
        lossy,
        move |s, now| {
            let id =
                *sock.get_or_insert_with(|| s.connect(Ipv4Addr::new(10, 200, n, 1), port, now));
            while sent < up2.len() {
                match s.send(id, &up2[sent..], now) {
                    Ok(n) => sent += n,
                    Err(_) => break,
                }
            }
            if sent == up2.len() && !closed {
                s.close(id, now);
                closed = true;
            }
            let mut buf = [0u8; 4096];
            loop {
                match s.recv(id, &mut buf, now) {
                    Ok(0) => {
                        let st = s.state(id).unwrap_or(State::Closed);
                        *r2.lock().unwrap() = Some((reply.clone(), st));
                        break;
                    }
                    Ok(n) => reply.extend_from_slice(&buf[..n]),
                    Err(_) => break,
                }
            }
        },
        |_| {},
    ) else {
        return Stack::new(
            stack::Config {
                mac: [0; 6],
                ip: Ipv4Addr::UNSPECIFIED,
                prefix_len: 0,
                gateway: None,
                tcp: tcb::Config::default(),
                backlog: 0,
            },
            Instant::now(),
        );
    };
    listener.set_nonblocking(false).unwrap();
    let (mut conn, peer) = listener.accept().unwrap();
    assert_eq!(peer.ip(), lab.ip);
    assert!(peer.port() >= 49152, "ephemeral port");
    conn.set_read_timeout(Some(Duration::from_secs(30)))
        .unwrap();
    let mut got = Vec::new();
    conn.read_to_end(&mut got).unwrap();
    assert!(
        got == upload,
        "Linux received {} of {} bytes intact?",
        got.len(),
        upload.len()
    );
    conn.write_all(b"thanks, all received").unwrap();
    drop(conn);
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some((r, st)) = result.lock().unwrap().clone() {
            assert_eq!(r, b"thanks, all received");
            // We closed first, so we are the side that waits out TIME-WAIT.
            assert!(matches!(st, State::TimeWait | State::Closed), "{st:?}");
            break;
        }
        assert!(
            Instant::now() < deadline,
            "stack never saw the reply and FIN"
        );
        thread::sleep(Duration::from_millis(10));
    }
    lab.finish()
}

#[test]
fn active_open_to_a_linux_listener() {
    let s = active_open(4, None);
    assert_eq!(s.stats.tcp_closed.retransmit_timeouts, 0);
}

#[test]
fn lossy_upload_to_linux() {
    // One-way bulk data: Linux's ACKs carry no data, so they count as duplicates (RFC 5681).
    let t = active_open(8, Some(7)).stats.tcp_closed;
    eprintln!("upload under loss: {t:?}");
    if t.segments_sent == 0 {
        return; // skipped
    }
    assert!(
        t.fast_retransmits > 0,
        "no fast retransmit on a one-way flow"
    );
}

#[test]
fn lossy_link_every_7th_frame_dropped_both_ways() {
    let Some(lab) = echo_lab(5, Some(7)) else {
        return;
    };
    let data = pattern(400_000, 0x77);
    let back = echo_round_trip(lab.addr(7), data.clone());
    assert!(
        back == data,
        "echo differs under loss ({} of {} bytes)",
        back.len(),
        data.len()
    );
    let t = lab.finish().stats.tcp_closed;
    eprintln!("under loss: {t:?}");
    assert!(
        t.retransmit_timeouts + t.fast_retransmits > 0,
        "we never had to retransmit"
    );
    assert!(
        t.out_of_order > 0,
        "Linux's segments after a gap were not buffered"
    );
}

#[test]
fn many_concurrent_clients() {
    let Some(lab) = echo_lab(6, None) else { return };
    let addr = lab.addr(7);
    let clients: Vec<_> = (0..24u8)
        .map(|i| {
            thread::spawn(move || {
                let data = pattern(40_000 + i as usize * 997, i);
                assert!(echo_round_trip(addr, data.clone()) == data, "client {i}");
            })
        })
        .collect();
    for c in clients {
        c.join().unwrap();
    }
    lab.finish();
}

#[test]
fn http_over_the_stack() {
    let http: Arc<Mutex<Option<Http>>> = Arc::new(Mutex::new(None));
    let h2 = http.clone();
    let Some(lab) = Lab::start(
        7,
        None,
        move |s, now| h2.lock().unwrap().as_mut().unwrap().poll(s, now),
        move |s| *http.lock().unwrap() = Some(Http::new(s, 80)),
    ) else {
        return;
    };
    let mut c = TcpStream::connect_timeout(&lab.addr(80), Duration::from_secs(5)).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
    c.write_all(format!("GET / HTTP/1.1\r\nHost: {}\r\n\r\n", lab.ip).as_bytes())
        .unwrap();
    let mut resp = String::new();
    c.read_to_string(&mut resp).unwrap();
    assert!(resp.starts_with("HTTP/1.1 200 OK\r\n"), "{resp}");
    let (head, body) = resp.split_once("\r\n\r\n").unwrap();
    let len: usize = head
        .lines()
        .find_map(|l| l.strip_prefix("Content-Length: "))
        .unwrap()
        .parse()
        .unwrap();
    assert_eq!(body.len(), len);
    assert!(body.contains("hello from a user-space TCP/IP stack"));
    drop(c); // our FIN lets the stack leave FIN-WAIT-2 for TIME-WAIT
    let _ = lab.host;
    lab.finish();
}

// ---- a minimal ping over a raw ICMP socket ----

extern "C" {
    fn socket(domain: c_int, ty: c_int, proto: c_int) -> c_int;
    fn sendto(
        fd: c_int,
        buf: *const u8,
        len: usize,
        flags: c_int,
        addr: *const u8,
        alen: u32,
    ) -> isize;
    fn recv(fd: c_int, buf: *mut u8, len: usize, flags: c_int) -> isize;
    fn setsockopt(fd: c_int, level: c_int, name: c_int, val: *const u8, len: u32) -> c_int;
    fn close(fd: c_int) -> c_int;
}

fn ping(dst: Ipv4Addr, count: u16) -> Vec<Duration> {
    const AF_INET: c_int = 2;
    const SOCK_RAW: c_int = 3;
    const SOL_SOCKET: c_int = 1;
    const SO_RCVTIMEO: c_int = 20;
    let fd = unsafe { socket(AF_INET, SOCK_RAW, 1) };
    assert!(fd >= 0, "raw socket: {}", std::io::Error::last_os_error());
    let tv: [i64; 2] = [1, 0]; // 1 s receive timeout
    unsafe { setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, tv.as_ptr() as *const u8, 16) };
    let mut sa = [0u8; 16];
    sa[..2].copy_from_slice(&(AF_INET as u16).to_ne_bytes());
    sa[4..8].copy_from_slice(&dst.octets());
    let id = std::process::id() as u16;
    let mut rtts = Vec::new();
    for seq in 1..=count {
        let req = tcpip::icmp::echo_request(id, seq, b"tcpip-ping-payload-0123456789");
        let t = Instant::now();
        let r = unsafe { sendto(fd, req.as_ptr(), req.len(), 0, sa.as_ptr(), 16) };
        assert_eq!(r as usize, req.len());
        let mut buf = [0u8; 1500];
        loop {
            let n = unsafe { recv(fd, buf.as_mut_ptr(), buf.len(), 0) };
            if n < 0 {
                break; // timeout
            }
            // A raw socket hands us the IP header too, and sees every ICMP packet on the host.
            let Ok((h, body)) = tcpip::ipv4::parse(&buf[..n as usize]) else {
                continue;
            };
            if h.src == dst
                && body.len() >= 8
                && body[0] == 0
                && body[4..6] == id.to_be_bytes()
                && body[6..8] == seq.to_be_bytes()
            {
                assert_eq!(&body[8..], b"tcpip-ping-payload-0123456789");
                rtts.push(t.elapsed());
                break;
            }
        }
    }
    unsafe { close(fd) };
    rtts
}
