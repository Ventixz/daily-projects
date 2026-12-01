//! Hardware-independent pieces of the kernel.
//!
//! Everything in here is plain `no_std` Rust that never touches a port, a
//! control register or a fixed physical address. That is what lets it be
//! unit-tested on the host with `cargo test -p kcore`: the kernel crate
//! supplies the hardware (VGA memory, page tables reached through CR3,
//! interrupt handlers) and this crate supplies the logic.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

pub mod executor;
pub mod frames;
pub mod heap;
pub mod multiboot;
pub mod paging;
pub mod ring;
pub mod scancode;
pub mod spin;
pub mod vga;
