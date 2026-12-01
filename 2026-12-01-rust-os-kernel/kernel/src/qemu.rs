//! Leaving QEMU from inside the guest.
//!
//! The runner starts QEMU with `-device isa-debug-exit,iobase=0xf4`. Writing
//! a value `v` to that port makes QEMU exit with status `(v << 1) | 1`, so
//! the exit status can never be 0 and the test harness maps 0x10 -> 33 to
//! "success".

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum ExitCode {
    Success = 0x10,
    Failed = 0x11,
}

pub fn exit(code: ExitCode) -> ! {
    unsafe { crate::cpu::outl(0xf4, code as u32) };
    // Without the device (real hardware, or a plain `qemu -kernel`) we keep running.
    crate::cpu::hlt_loop()
}
