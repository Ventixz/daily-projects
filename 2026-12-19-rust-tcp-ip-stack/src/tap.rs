//! The Linux TAP device: a virtual Ethernet interface whose other end is a file
//! descriptor. Every read returns one frame the kernel sent; every write injects one.
//!
//! Also here: the few ioctls that give the host side of the interface an address and
//! bring it up (what `ip addr add` and `ip link set up` do), and `poll(2)`.
//! Declared by hand to stay dependency-free.

use std::ffi::c_int;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::net::Ipv4Addr;
use std::os::fd::AsRawFd;
use std::time::Duration;

extern "C" {
    fn ioctl(fd: c_int, req: std::ffi::c_ulong, ...) -> c_int;
    fn socket(domain: c_int, ty: c_int, proto: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
    fn poll(fds: *mut PollFd, n: std::ffi::c_ulong, timeout_ms: c_int) -> c_int;
}

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

const TUNSETIFF: std::ffi::c_ulong = 0x400454ca;
const IFF_TAP: i16 = 0x0002;
const IFF_NO_PI: i16 = 0x1000;
const SIOCGIFFLAGS: std::ffi::c_ulong = 0x8913;
const SIOCSIFFLAGS: std::ffi::c_ulong = 0x8914;
const SIOCSIFADDR: std::ffi::c_ulong = 0x8916;
const SIOCSIFNETMASK: std::ffi::c_ulong = 0x891c;
const IFF_UP: i16 = 0x1;
const IFF_RUNNING: i16 = 0x40;
const AF_INET: c_int = 2;
const SOCK_DGRAM: c_int = 2;
const POLLIN: i16 = 0x1;

/// `struct ifreq`: a 16-byte name and a 24-byte union (we use the flags and sockaddr arms).
#[repr(C)]
struct IfReq {
    name: [u8; 16],
    data: [u8; 24],
}

impl IfReq {
    fn new(name: &str) -> io::Result<IfReq> {
        if name.is_empty() || name.len() > 15 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "interface name must be 1-15 bytes",
            ));
        }
        let mut r = IfReq {
            name: [0; 16],
            data: [0; 24],
        };
        r.name[..name.len()].copy_from_slice(name.as_bytes());
        Ok(r)
    }
    fn set_flags(&mut self, f: i16) {
        self.data[..2].copy_from_slice(&f.to_ne_bytes());
    }
    fn flags(&self) -> i16 {
        i16::from_ne_bytes([self.data[0], self.data[1]])
    }
    /// `struct sockaddr_in`: family (host order), port, address (network order).
    fn set_addr(&mut self, ip: Ipv4Addr) {
        self.data = [0; 24];
        self.data[..2].copy_from_slice(&(AF_INET as u16).to_ne_bytes());
        self.data[4..8].copy_from_slice(&ip.octets());
    }
}

fn check(r: c_int) -> io::Result<c_int> {
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(r)
    }
}

pub struct Tap {
    file: File,
    pub name: String,
}

impl Tap {
    /// Creates (or attaches to) TAP interface `name`. Needs CAP_NET_ADMIN.
    pub fn open(name: &str) -> io::Result<Tap> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open("/dev/net/tun")?;
        let mut req = IfReq::new(name)?;
        req.set_flags(IFF_TAP | IFF_NO_PI); // raw Ethernet frames, no 4-byte packet-info prefix
        check(unsafe { ioctl(file.as_raw_fd(), TUNSETIFF, &mut req as *mut IfReq) })?;
        let end = req.name.iter().position(|&b| b == 0).unwrap_or(16);
        let name = String::from_utf8_lossy(&req.name[..end]).into_owned();
        Ok(Tap { file, name })
    }

    /// Gives the *host* end of the link an address and brings it up. Our stack is a
    /// separate machine on that subnet with its own IP and MAC.
    pub fn configure_host(&self, ip: Ipv4Addr, prefix_len: u8) -> io::Result<()> {
        // IPv6 would only add router solicitations to the frames we drop. Best effort.
        let _ = std::fs::write(
            format!("/proc/sys/net/ipv6/conf/{}/disable_ipv6", self.name),
            "1",
        );
        let sock = check(unsafe { socket(AF_INET, SOCK_DGRAM, 0) })?;
        let res = (|| {
            let mut req = IfReq::new(&self.name)?;
            req.set_addr(ip);
            check(unsafe { ioctl(sock, SIOCSIFADDR, &mut req as *mut IfReq) })?;
            let mask = if prefix_len == 0 {
                0
            } else {
                u32::MAX << (32 - prefix_len)
            };
            req.set_addr(Ipv4Addr::from(mask));
            check(unsafe { ioctl(sock, SIOCSIFNETMASK, &mut req as *mut IfReq) })?;
            let mut req = IfReq::new(&self.name)?;
            check(unsafe { ioctl(sock, SIOCGIFFLAGS, &mut req as *mut IfReq) })?;
            let f = req.flags() | IFF_UP | IFF_RUNNING;
            req.set_flags(f);
            check(unsafe { ioctl(sock, SIOCSIFFLAGS, &mut req as *mut IfReq) })?;
            Ok(())
        })();
        unsafe { close(sock) };
        res
    }

    /// Waits up to `timeout` for a frame. Returns false on timeout.
    pub fn wait_readable(&self, timeout: Duration) -> io::Result<bool> {
        let mut p = PollFd {
            fd: self.file.as_raw_fd(),
            events: POLLIN,
            revents: 0,
        };
        let ms = timeout.as_millis().min(i32::MAX as u128) as c_int;
        loop {
            match check(unsafe { poll(&mut p, 1, ms) }) {
                Ok(n) => return Ok(n > 0),
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
    }

    pub fn read_frame(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf)
    }

    pub fn write_frame(&mut self, frame: &[u8]) -> io::Result<()> {
        let n = self.file.write(frame)?;
        if n != frame.len() {
            return Err(io::Error::new(
                io::ErrorKind::WriteZero,
                "short write to TAP",
            ));
        }
        Ok(())
    }
}

/// Moves frames between a TAP device and a stack until `app` returns false.
/// `app` runs after every batch of input and every timer tick.
///
/// `drop_in` / `drop_out` decide, per frame, whether to lose it: a way to put a lossy
/// link between our stack and the kernel's.
/// Decides, per frame, whether the simulated link loses it.
pub type DropFn<'a> = Box<dyn FnMut(&[u8]) -> bool + 'a>;

pub struct Driver<'a> {
    pub drop_in: DropFn<'a>,
    pub drop_out: DropFn<'a>,
}

impl Default for Driver<'_> {
    fn default() -> Self {
        Driver {
            drop_in: Box::new(|_| false),
            drop_out: Box::new(|_| false),
        }
    }
}

impl Driver<'_> {
    pub fn run(
        &mut self,
        tap: &mut Tap,
        stack: &mut crate::Stack,
        mut app: impl FnMut(&mut crate::Stack, std::time::Instant) -> bool,
    ) -> io::Result<()> {
        use std::time::Instant;
        let mut buf = vec![0u8; 65536];
        loop {
            let now = Instant::now();
            let wait = stack
                .next_deadline()
                .map(|d| d.saturating_duration_since(now))
                .unwrap_or(Duration::from_millis(10))
                .min(Duration::from_millis(10));
            if tap.wait_readable(wait)? {
                // Drain everything that is ready before running timers.
                loop {
                    let n = tap.read_frame(&mut buf)?;
                    if !(self.drop_in)(&buf[..n]) {
                        stack.receive(&buf[..n], Instant::now());
                    }
                    if !tap.wait_readable(Duration::ZERO)? {
                        break;
                    }
                }
            }
            let now = Instant::now();
            let keep_going = app(stack, now);
            stack.poll(now);
            while let Some(f) = stack.pop_frame() {
                if !(self.drop_out)(&f) {
                    tap.write_frame(&f)?;
                }
            }
            if !keep_going {
                return Ok(());
            }
        }
    }
}
