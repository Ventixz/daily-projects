//! A user-space TCP/IP stack: Ethernet, ARP, IPv4, ICMP echo and TCP, driven through a
//! Linux TAP device. Following "Let's code a TCP/IP stack" (saminiir.com), in Rust,
//! with no dependencies.

pub mod apps;
pub mod arp;
pub mod checksum;
pub mod ether;
pub mod icmp;
pub mod ipv4;
pub mod stack;
pub mod tap;
pub mod tcb;
pub mod tcp;

pub use stack::{Config, Error, SocketId, Stack};
pub use tcb::State;
