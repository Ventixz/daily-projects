//! End-to-end tests: boot the real kernel in QEMU and check what it does.
//!
//! Needs the kernel to be built first (`make kernel`, which `make test`
//! does). Set KERNEL_ELF to test a different build.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use runner::elf::{find_multiboot_header, to_elf32};
use runner::qemu::{EXIT_FAILED, EXIT_NO_LONG_MODE, EXIT_SUCCESS, Options, Qemu};

const TIMEOUT: Duration = Duration::from_secs(120);

fn image() -> &'static PathBuf {
    static IMAGE: OnceLock<PathBuf> = OnceLock::new();
    IMAGE.get_or_init(|| {
        let elf = std::env::var_os("KERNEL_ELF")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/x86_64-unknown-none/debug/kernel"));
        let bytes = std::fs::read(&elf).unwrap_or_else(|e| panic!("{}: {e}. Build the kernel first with `make kernel`.", elf.display()));
        let image = to_elf32(&bytes).expect("kernel converts to ELF32");
        let out = std::env::temp_dir().join(format!("kernel-under-test-{}.elf", std::process::id()));
        std::fs::write(&out, image).unwrap();
        out
    })
}

fn boot(opts: Options) -> (i32, String) {
    Qemu::spawn(image(), &opts).expect("start QEMU").wait_exit(TIMEOUT).unwrap()
}

fn boot_mode(mode: &str) -> (i32, String) {
    boot(Options {
        append: Some(format!("test={mode}")),
        ..Default::default()
    })
}

#[test]
fn image_has_a_multiboot_header_in_the_first_8k() {
    let bytes = std::fs::read(image()).unwrap();
    let offset = find_multiboot_header(&bytes).expect("Multiboot header");
    assert!(offset < 8192);
}

#[test]
fn in_kernel_suite_passes() {
    let (code, out) = boot_mode("suite");
    assert_eq!(code, EXIT_SUCCESS, "{out}");
    assert!(out.contains("Hello from a Rust kernel!"));
    assert!(out.contains("all 19 kernel tests passed"), "{out}");
    assert!(!out.contains("[failed]"));
}

#[test]
fn should_panic_mode_reaches_the_panic_handler() {
    let (code, out) = boot_mode("should_panic");
    assert_eq!(code, EXIT_SUCCESS, "{out}");
    assert!(
        out.contains("[ok] panicked as expected: assertion `left == right` failed: deliberate failure"),
        "{out}"
    );
}

#[test]
fn stack_overflow_hits_the_guard_page_and_double_faults_onto_the_ist_stack() {
    let (code, out) = boot_mode("stack_overflow");
    assert_eq!(code, EXIT_SUCCESS, "{out}");
    assert!(out.contains("EXCEPTION: DOUBLE FAULT"), "{out}");
    // The faulting RSP is inside the unmapped guard page 0x5555_5555_0000..+4K.
    let rsp = out
        .split("rsp 0x")
        .nth(1)
        .and_then(|s| u64::from_str_radix(s.split_whitespace().next()?.trim_end_matches(','), 16).ok())
        .expect("rsp in output");
    assert!((0x5555_5555_0000..0x5555_5555_1000).contains(&rsp), "rsp {rsp:#x}");
}

#[test]
fn page_fault_reports_the_address_and_access() {
    let (code, out) = boot_mode("page_fault");
    assert_eq!(code, EXIT_SUCCESS, "{out}");
    assert!(out.contains("page not present on write of CR2=0xdeadbeef000"), "{out}");
}

#[test]
fn unknown_mode_fails_loudly() {
    let (code, out) = boot_mode("no_such_test");
    assert_eq!(code, EXIT_FAILED, "{out}");
    assert!(out.contains("unknown test mode \"no_such_test\""), "{out}");
}

#[test]
fn cpu_without_long_mode_gets_an_error_not_a_reboot_loop() {
    let (code, out) = boot(Options {
        cpu: Some("qemu32".into()),
        ..Default::default()
    });
    assert_eq!(code, EXIT_NO_LONG_MODE, "{out}");
    assert!(out.contains("does not support 64-bit long mode"), "{out}");
}

#[test]
fn shell_runs_commands_typed_on_the_ps2_keyboard() {
    let mut q = Qemu::spawn(
        image(),
        &Options {
            monitor: true,
            ..Default::default()
        },
    )
    .expect("start QEMU");
    q.wait_for("Type `help` for a list of commands.", TIMEOUT).unwrap();

    q.type_text("echo Hello, World!\n").unwrap();
    q.wait_for("\nHello, World!\n", TIMEOUT).unwrap();

    // Backspace removes the typo before the command runs.
    q.type_text("translaxx\x08\x08te b8000\n").unwrap();
    q.wait_for("0xb8000 -> 0xb8000 (Size2M page", TIMEOUT).unwrap();

    q.type_text("translate 444444440000\n").unwrap();
    q.wait_for("0x444444440000 -> 0x", TIMEOUT).unwrap();
    q.type_text("translate 555555550000\n").unwrap();
    q.wait_for("0x555555550000 is not mapped", TIMEOUT).unwrap();

    q.type_text("int3\n").unwrap();
    q.wait_for("EXCEPTION: BREAKPOINT", TIMEOUT).unwrap();

    q.type_text("mem\n").unwrap();
    q.wait_for("keyboard: 0 scancodes dropped", TIMEOUT).unwrap();

    q.type_text("bogus\n").unwrap();
    q.wait_for("unknown command: bogus", TIMEOUT).unwrap();

    q.type_text("exit\n").unwrap();
    let (code, out) = q.wait_exit(TIMEOUT).unwrap();
    assert_eq!(code, EXIT_SUCCESS, "{out}");
    assert!(out.contains("bye"));
}
