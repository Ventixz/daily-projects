# Learning: Write an OS in pure Rust (a small x86_64 kernel)

**Source:** "Writing an OS in Rust" by Philipp Oppermann (<https://os.phil-opp.com/>). It is listed in
the Rust section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
os.phil-opp.com could not be reached from the build environment (the proxy refused the connection),
so this project follows the series' **outline** and does not follow its text or code. That outline is: a freestanding binary, a minimal kernel,
VGA text mode, testing, CPU exceptions, double faults, hardware interrupts, paging, heap allocation,
allocator designs and async/await. Everything is written from scratch in Rust and assembly with **no
crates at all**, on **stable** Rust.

> Written by the daily-project routine (Claude), not by the repo owner.

![The kernel's shell in QEMU: help, translate, mem and uptime](docs/shell.png)

(That screenshot is a real `screendump` from QEMU after typing those commands on the emulated
keyboard.)

## What it is

A kernel that QEMU boots directly with `-kernel`. It:

- switches the CPU from 32-bit protected mode to 64-bit long mode in its own assembly (`boot.s`);
- prints to the VGA text screen and the serial port;
- sets up a GDT and a TSS, with a separate stack for double faults, and an IDT covering all 32 CPU
  exceptions plus 16 hardware IRQs;
- remaps the 8259 PICs, runs the PIT timer at 100 Hz, and reads the PS/2 keyboard;
- reads the memory map from the Multiboot info, hands out physical frames, and builds its own page
  tables for a 1 MiB heap and a 64 KiB stack with an unmapped guard page below it;
- has three heap allocators (bump, linked list with merging, and fixed-size blocks), and uses the
  last one as its `#[global_allocator]`, so `Box`, `Vec`, `Rc` and `format!` work;
- runs `async` tasks on its own executor: a shell fed by keyboard interrupts, and a clock in the
  corner fed by timer interrupts.

## Run it

You need Rust (stable; `rust-toolchain.toml` adds the `x86_64-unknown-none` target automatically)
and QEMU (`qemu-system-x86_64`). On Debian/Ubuntu: `sudo apt install qemu-system-x86`. On macOS:
`brew install qemu`.

```
make run            # boot in a QEMU window; type `help`
make run-curses     # the same, with the VGA screen drawn in your terminal (quit: type `exit`)
make test           # 63 host unit tests + 8 QEMU boot tests (19 tests run inside the kernel), ~5 s
make e2e-release    # the QEMU tests again, against an optimised build
make image          # build/kernel.multiboot.elf, bootable with `qemu-system-x86_64 -kernel`
make clippy         # clippy with -D warnings for the host crates and the kernel
```

**Windows 11:** use WSL (`wsl --install -d Ubuntu`, then install Rust and `qemu-system-x86` inside
it and run the commands above). `make run` opens a window through WSLg; `make run-curses` works in
any terminal. QEMU also has a native Windows build, and the runner only needs `qemu-system-x86_64`
on `PATH`, but I did not test that.

## Shell commands

| Command | What it does |
|---|---|
| `help` | the list |
| `uptime` | timer ticks since boot, and seconds |
| `mem` | frames used/free, heap free bytes and cached blocks per size class, dropped scancodes |
| `translate <hex>` | walks the live page tables for a virtual address and prints the physical address, page size and flags |
| `echo <text>` | prints text |
| `int3` | raises a breakpoint exception; the handler prints it and returns |
| `clear` | clears the screen |
| `exit` | leaves QEMU (exit status 33, which the runner reports as success) |

Things to try: `translate b8000` (the VGA buffer, in the boot code's 2 MiB identity map),
`translate 444444440000` (the heap: a 4 KiB page in tables the kernel built itself), and
`translate 555555550000` (the stack's guard page: not mapped, on purpose).

## Layout

```
kcore/      no_std library with all the logic that doesn't touch hardware; unit-tested on the host
  vga.rs          80x25 text grid: colours, scrolling, wrapping, backspace (behind a trait)
  scancode.rs     PS/2 scancode set 1 -> keys -> characters (Shift, Caps Lock, Ctrl, E0/E1 prefixes)
  multiboot.rs    parse the Multiboot info, memory map and command line from byte slices
  frames.rs       physical frame allocator over the memory map, skipping reserved ranges
  paging.rs       4-level page tables: indices, translate (incl. huge pages), map_4k, unmap_4k
  heap/           bump, linked_list (address-ordered, merging), fixed_block (size classes + fallback)
  executor.rs     async executor whose wakers are a single atomic flag
  ring.rs         lock-free single-producer single-consumer queue (interrupt -> task)
  spin.rs         spinlock mutex
kernel/     the kernel binary (target x86_64-unknown-none)
  boot.s          Multiboot header; 32-bit entry; CPUID check; identity map; enter long mode
  isr.s           48 interrupt entry stubs + the common save/restore path
  linker.ld       load at 1 MiB, Multiboot header first
  main.rs         kernel_main, stack switch, test modes, panic handler
  gdt.rs          GDT + TSS with the double-fault IST stack
  interrupts.rs   IDT, PIC remap, PIT, exception and IRQ dispatch
  memory.rs       frame allocator setup, mapping the heap and the guarded stack, TLB flushes
  allocator.rs    the #[global_allocator]
  task/           run loop (halt when idle), keyboard stream, timer sleep
  shell.rs        the command line and the clock
  ktests.rs       19 tests that run inside the kernel
runner/     host tool: ELF64 -> ELF32 conversion, QEMU driver, and the QEMU end-to-end tests
```

## Tests

**Host unit tests (`cargo test -p kcore -p runner --lib`, 63 tests):**

- **Allocators (15):**
  - A shared stress test makes thousands of random allocations and frees with alignments from 1 to
    64. It checks alignment, bounds and overlap, fills each block with a tag byte, and checks the tag
    is intact when the block is freed. It runs against all three allocators.
  - For the linked list, after each stress run the free list must be exactly one region the size
    of the whole heap again, which proves merging works.
  - Smaller tests cover first fit, out-of-order frees merging, alignment padding becoming a free
    region, minimum block size, exhaustion, size-class selection and LIFO reuse.
- **Paging (8)**, on fake physical memory (a `Vec` of tables):
  - index splitting and canonical addresses;
  - `map_4k` builds exactly three new tables, then reuses them;
  - double mapping, misalignment, non-canonical addresses and running out of frames are errors;
  - 2 MiB and 1 GiB huge pages translate correctly and block 4 KiB mappings below them;
  - the USER bit propagates to parent tables;
  - unmap returns the frame.
- **Scancodes (9):** letters with release codes, Shift held across keys, Caps Lock with and without
  Shift, `E0` keys (arrows, keypad Enter, right Ctrl), an `E0` prefix that applies to one byte only,
  Ctrl+letter control codes, the 6-byte Pause sequence being swallowed, F-keys, and every printable
  ASCII character being typeable.
- **Others:** the spinlock (8 threads, no lost updates), the ring buffer (FIFO order, full queue, wrap-around over 10,000 items, and 200,000
  items through a real producer thread). The executor (interleaving at yields, a blocked task not
  being polled until another thread wakes it, a wake during a poll not being lost). VGA (scrolling,
  wrapping, colours, non-ASCII). Multiboot parsing (flag-gated fields, QEMU-style maps, bigger entry
  sizes, truncated input). The frame allocator. ELF32 conversion and Multiboot header detection.
  QEMU key names.

**QEMU end-to-end tests (`cargo test -p runner --test qemu`, 8 tests):**

- `test=suite` runs the **19 in-kernel tests**:
  - GDT and TSS are loaded, and `println!` really reaches VGA memory;
  - `int3` returns, and the timer ticks;
  - the code runs on the guarded stack, and identity-map and heap translations are right;
  - map, write, unmap; remapping a page shows the new frame, so the TLB was flushed;
  - frames are distinct; `Box`, `Vec`, `Rc` and `format!` work; 2 MiB of allocations fit in a
    1 MiB heap (so memory is reused); large allocations go to the fallback;
  - async tasks interleave, and ready tasks don't wait for a timer tick;
  - `sleep` is woken by the timer interrupt, in deadline order, with under 20 polls in total;
  - queued scancodes decode to "Hi".
- `test=should_panic`: a failed assertion reaches the panic handler.
- `test=stack_overflow`: infinite recursion hits the guard page, and the double fault handler runs on
  the IST stack. The test checks that the reported RSP is inside the guard page.
- `test=page_fault`: a write to `0xdeadbeef000` is reported with the right address and access type.
- An unknown test mode fails with exit status 35.
- `-cpu qemu32` (no long mode) prints an error from the 32-bit boot code and exits with status 37
  instead of crashing.
- **The shell, driven through the real PS/2 keyboard:** the runner types into QEMU's monitor with
  `sendkey` and reads the serial port. It covers `echo` with Shift and punctuation, backspace,
  `translate` (identity map, heap, guard page), `int3`, `mem`, an unknown command, and `exit`.

I checked that the tests can fail by breaking the code on purpose, one change at a time:

| Bug introduced | Result |
|---|---|
| Double fault entry has no IST stack | the stack-overflow test fails (triple fault, QEMU resets) |
| Timer handler sends no EOI | 2 QEMU tests fail: one tick, then no more |
| PICs not remapped (IRQs on vectors 8-15) | 5 QEMU tests fail: the first timer tick looks like a double fault |
| Free list never merges with the previous region | 3 allocator tests fail |
| `E0` prefix never cleared | 2 scancode tests fail |
| No `invlpg` after unmapping | in-kernel `remapping_a_page_flushes_the_tlb` fails |
| Run loop halts even when a task is ready | in-kernel `ready_tasks_do_not_wait_for_the_timer` fails |

The last two were missed by my first version of the tests. That version checked mappings with a
software page-table walk, which never touches the TLB, and nothing measured latency. I added the two
tests to close those gaps.

## How it differs from the blog series

The series uses the `bootloader` crate and `bootimage` tool, the `x86_64`, `pic8259`,
`pc-keyboard`, `spin`, `lazy_static`, `linked_list_allocator`, `crossbeam` and `futures` crates,
and nightly Rust (for `abi_x86_interrupt` and `custom_test_frameworks`). This version has no
dependencies, so each of those became something to write:

- **Booting:** QEMU's built-in Multiboot loader plus about 100 lines of assembly that enter long
  mode, instead of the `bootloader` crate. QEMU's loader rejects 64-bit ELF files, so the runner
  rewrites the ELF headers as 32-bit ones (the same job as `objcopy -O elf32-i386`).
- **Interrupts:** assembly stubs that save registers and call one Rust `extern "C"` dispatcher,
  instead of the unstable `extern "x86-interrupt"` calling convention. That is what keeps the build
  on stable Rust.
- **Tests:** one kernel image, with the test chosen by the command line (`-append test=...`),
  instead of the unstable custom test framework and one binary per integration test.
- **Paging:** the boot code identity-maps 1 GiB, and the kernel reaches page tables through that
  map, instead of the bootloader mapping all physical memory at an offset.
- **The linked-list allocator** keeps its free list sorted by address and merges neighbours. The
  series' version doesn't merge.
- **The executor** marks a task as woken with an atomic flag and scans for flagged tasks, instead
  of pushing task IDs into a lock-free MPMC queue.

## What this project teaches

1. **Before `main` there is a lot of machine to set up, and the order is forced.**
   - Long mode requires paging, so page tables have to exist before the switch.
   - Paging requires PAE, and the switch also needs the LME bit in an MSR.
   - Then a far jump into a code segment whose descriptor has the "64-bit" bit set.
   - Only then can compiled Rust run, because it was compiled for 64-bit.
   - A detail that is easy to miss: the upper 32 bits of every register are undefined after the
     switch. That is why `boot.s` does `movl %edi, %edi` before passing the Multiboot arguments to
     Rust.
2. **An interrupt is a function call that the hardware makes at an arbitrary moment.**
   - The CPU pushes only five registers. Everything else must be saved by the stub, or the
     interrupted code finds its registers changed.
   - The stack has to be 16-byte aligned before calling Rust. 22 pushes of 8 bytes keep the CPU's
     alignment.
   - The old PICs need an end-of-interrupt for every IRQ, or they never send another. Skipping
     that is one of the "one tick, then nothing" bugs in the table above.
3. **Exceptions can fail too, and the fix is a known-good stack.**
   - A stack overflow page-faults on the guard page.
   - The CPU then tries to push the fault's frame onto the same overflowing stack, fails, and
     raises a double fault.
   - If that fails as well, it's a triple fault, and the machine resets.
   - The TSS's Interrupt Stack Table exists for this: the double fault IDT entry says "switch to
     stack 1 first". The stack-overflow test shows the whole chain, and the faulting RSP it reports
     sits exactly inside the guard page.
4. **Virtual memory needs a way to reach physical memory.**
   - The CPU walks the page tables using physical addresses, but the kernel can only dereference
     virtual ones. So to edit a table, the kernel needs some mapping of the table's frame.
   - Here, the boot code's identity map is that mapping, which is why the frame allocator is
     capped at 1 GiB.
   - `kcore::paging` takes that choice as a `phys_to_virt` closure. That is also how its tests run
     on a `Vec`.
   - Changing a present mapping requires `invlpg`. The CPU caches translations, and the remap test
     shows QEMU reading through the stale one when the flush is missing.
5. **An allocator's free list can live inside the free memory.**
   - Each free region starts with a node holding its size and a pointer to the next free region,
     so the list costs nothing extra. The price is a minimum block size.
   - Keeping the list sorted by address makes merging an O(1) check of the two neighbours at the
     insertion point.
   - Size classes in front of it turn the common small allocations into a push or a pop.
6. **Code that interrupts can reach must never block.**
   - Normal code can be interrupted anywhere, including while it holds a spinlock. If the handler
     then takes the same lock, the kernel deadlocks.
   - The keyboard handler only does lock-free things: it pushes into an SPSC ring buffer and sets
     an atomic "woken" flag.
   - Locks that both sides share are taken with interrupts disabled (`without_interrupts`). That
     includes the heap, because an interrupt could drop the last `Arc` of something.
7. **`async` in a kernel is a state machine plus `hlt`.**
   - A future that can't make progress stores its waker and returns `Pending`.
   - The interrupt handler wakes it, and the run loop polls only woken tasks.
   - When nothing is ready, the run loop executes `sti; hlt`. These two instructions are atomic
     with respect to interrupts, so a wake-up can't land between "nothing is ready" and going to
     sleep. Get that wrong and the shell feels laggy. The `ready_tasks_do_not_wait_for_the_timer`
     test catches it.

## Limits

- Single core: no APIC, no SMP. The locks assume one CPU.
- Ring 0 only: no user mode, processes or system calls.
- Physical frames are never freed. A missing intermediate table is created, but empty ones are
  never removed.
- The NX bit is not used (EFER.NXE is off), so the heap and stack are executable.
- The keyboard layout is US only, and the keypad ignores Num Lock.
- Only tested under QEMU 8.2 on Linux, not on real hardware. The boot path is BIOS + Multiboot 1,
  so UEFI-only machines would need GRUB or another Multiboot loader.
