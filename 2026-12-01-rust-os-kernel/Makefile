# Everything goes through cargo; this file just names the common commands.
#
#   make test           host unit tests + every QEMU boot test
#   make e2e-release    the QEMU tests again, against a release build
#   make run            boot the shell in a QEMU window
#   make run-curses     boot the shell with the VGA screen drawn in this terminal
#   make image          write build/kernel.multiboot.elf (bootable with qemu -kernel)

KERNEL := target/x86_64-unknown-none/debug/kernel
RUNNER := cargo run -q -p runner --

.PHONY: all kernel test unit e2e e2e-release run run-curses image clippy fmt clean

all: kernel

kernel:
	cargo build -p kernel --target x86_64-unknown-none

unit:
	cargo test -p kcore -p runner --lib

e2e: kernel
	cargo test -p runner --test qemu

test: unit e2e

# The same QEMU tests against an optimised kernel.
e2e-release:
	cargo build -p kernel --target x86_64-unknown-none --release
	KERNEL_ELF=$(CURDIR)/target/x86_64-unknown-none/release/kernel cargo test -p runner --test qemu

run: kernel
	$(RUNNER) $(KERNEL) run

run-curses: kernel
	$(RUNNER) $(KERNEL) run curses

image: kernel
	mkdir -p build
	$(RUNNER) $(KERNEL) image build/kernel.multiboot.elf

clippy:
	cargo clippy -p kcore -p runner --all-targets -- -D warnings
	cargo clippy -p kernel --target x86_64-unknown-none -- -D warnings

fmt:
	cargo fmt --all

clean:
	cargo clean
	rm -rf build
