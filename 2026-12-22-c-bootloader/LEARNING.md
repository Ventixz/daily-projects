# Learning: a bootloader in C

**Source:** "Write a Bootloader in C" ([3zanders.co.uk](http://3zanders.co.uk/2017/10/13/writing-a-bootloader/)),
listed under C/C++ in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial site couldn't be reached from the build environment. This project covers the ground its title
promises (boot sector, 32-bit protected mode, C code), and then goes on to load a separate kernel file. None
of the tutorial's text or code was seen or copied.

> Written by the daily-project routine (Claude), not by the repo owner.

## What it does

It boots a PC from nothing. The BIOS loads one 512-byte sector, and everything after that is in this folder:

```
loader: stage 2 running in 32-bit protected mode
A20: already on
disk: drive 0x80, LBA reads
kernel: 6464 bytes from sector 13, CRC-32 0aff1c9b ok
kernel: loaded at 0x100000-0x109e28, entry 0x100000

kernel: hello from C, above 1 MiB
kernel: .data intact, .bss zeroed
kernel: boot drive 0x80, command line "hello=world"
  0000000000000000-000000000009fbff usable
  ...
kernel: 127 MiB usable
kernel: all checks passed
```

1. **Stage 1** (`boot/stage1.S`) is the boot sector. It loads stage 2 from the next sectors, checks it, and jumps to it.
2. **Stage 2** (`boot/entry.S`, `loader/`) switches to 32-bit mode and starts C code. The C code turns on
   the A20 line, asks for the memory map, reads the kernel from disk, checks it and loads it.
3. **The kernel** (`kernel/`) is a small ELF program. It checks that it was loaded correctly and prints what it was given.

## Run it

Linux with GCC, binutils, Python 3 and QEMU. On Windows 11 use WSL 2 (`wsl --install -d Ubuntu`).

```sh
sudo apt install build-essential qemu-system-x86 python3
make run                       # in the terminal; Ctrl-A then X quits
make run-window                # in a window
make run CMDLINE="hi there"    # pass another command line
make test                      # unit tests, then 23 boot tests
```

The image should also start a real PC that has BIOS or legacy (CSM) boot, but it has only been tried in QEMU.
UEFI-only machines can't boot it. Writing it to a USB stick with `dd` erases the stick.

## Layout

| File | What it holds |
|---|---|
| `boot/stage1.S` | The boot sector: disk reads with retries, checksum of stage 2. Code and data fit in the first 436 bytes. |
| `boot/entry.S` | The switch to protected mode, and `bios_int()`, which goes back to real mode for one BIOS call. |
| `loader/loader.c` | A20, memory map, disk reads, and the order everything happens in. |
| `loader/logic.c` | CRC-32, sector arithmetic, memory-map cleanup, ELF loading. No hardware, so it's tested on the host. |
| `common/` | Screen and serial output, and the struct passed from loader to kernel. |
| `tools/mkimage.c` | Host program that puts the pieces into a disk image and fills in sizes and checksums. |
| `tests/` | `unit.c` (host), `boot_test.py` (QEMU), and `chain.S`, a boot sector that imitates an unfriendly BIOS. |

Where things sit in memory:

| Address | Contents |
|---|---|
| `0x7C00` | Stage 1. The stack grows down from here. |
| `0x8000`–`0xFFFF` | Stage 2 with its data |
| `0x10000`–`0x17FFF` | Disk buffer the BIOS writes into |
| `0x100000` (1 MiB) up | The kernel's segments |
| `0x1000000` (16 MiB) up | The kernel file as read from disk |

## What I learned

**1. The far jump does the mode switch, not the CR0 bit.** Setting bit 0 of CR0 turns protected mode on, but the
CPU keeps decoding 16-bit code until CS is reloaded. A jump to `selector:offset` does that. The selector picks a
GDT entry, and one bit in that entry says "this code is 32-bit". Going back has to pass through a *16-bit* GDT
entry first, because the CPU keeps the segment's size from protected mode. When I skipped that step, almost every
boot test failed.

**2. You can call the BIOS from C.** Protected-mode C can't use `int 0x13`, since those routines are 16-bit code.
`bios_int(number, &regs)` drops to real mode, loads the registers, runs the interrupt, saves the results and comes
back. It works because the code and the stack both sit below 64 KiB, where the same address is valid in both modes.
After that, the disk driver and the memory-map reader are ordinary C, and any drive the BIOS can read works: hard
disk, AHCI, floppy and USB stick are all tested.

**3. There are two ways to read a disk, and floppies only have the old one.** Hard disks take a plain sector
number (LBA). Floppies need cylinder, head and sector. Sectors count from 1, the others from 0, and the top two
cylinder bits are packed into the sector register. Both stages ask the BIOS which way works, and fall back.

**4. A failed disk read changes your request.** The LBA call takes a small struct holding the number of sectors. On
an error the BIOS writes back how many it *did* read, which is often 0. If you retry with the same struct, you ask
for 0 sectors, and that succeeds. The boot then carries on with garbage. The fix is to set the count again on every
try. QEMU's `blkdebug` driver can make a chosen sector fail once or always, which is how the tests cover this.

**5. The A20 line.** For compatibility with the 8086, a PC may start with address bit 20 forced to 0, so 1 MiB is
the same byte as address 0. A kernel loaded at 1 MiB would land on top of the interrupt table. The loader checks by
writing to both addresses, then tries the BIOS, the keyboard controller, and port 0x92. Bit 0 of both of those
ports resets the machine, so it must be left alone. QEMU starts with A20 on, so three test builds switch it off
first and block the earlier methods, to see each one work.

**6. Zeroed memory hides bugs.** Neither `.bss` section is stored in full in the image, so stage 2 has to clear its
own, and then clear the kernel's. When I removed the first one, every test still passed, because QEMU's memory
starts as zeroes. A real PC's doesn't. The `chain.S` test now fills that memory with `0xCC` before stage 2 is
loaded, and the bug shows. For the kernel's `.bss`, the unit tests load into memory filled with `0xEE`.

**7. The BIOS memory map needs cleaning.** The list from `int 0x15, EAX=0xE820` may be unsorted, may overlap, and
may have empty entries. `memmap_clean()` cuts all ranges at every edge, gives each piece the strictest type that
covers it, and merges neighbours. A test compares it with a byte-by-byte model on 3,000 random maps. The loader then
checks the map before loading anything above 1 MiB, so a machine with 8 MB gets a clear message.

**8. Don't trust the kernel file.** `elf_load()` runs every check before it writes a byte. The classic mistake is
`offset + size > file_size`: with 32-bit numbers the sum can wrap around and look small. `size > file_size - offset`
is safe once you know `offset <= file_size`. The tests cover each refusal, every truncated length, and 50,000
randomly damaged headers under AddressSanitizer.

**9. Boot sectors carry habits from real machines.** Some BIOSes write drive parameters into bytes 3–89 of a USB
stick's boot sector, so the code starts at byte 90. Some start at `07C0:0000` instead of `0000:7C00`. Some only boot
a USB disk that has an active partition, so `mkimage` writes one.

## Testing

- **Unit tests:** 3,660 checks on `logic.c`, built with AddressSanitizer and UBSan.
- **Boot tests:** 23, reading the serial port, the screen memory and QEMU's exit code. They cover the drive types
  above, 5 GiB and 8 MiB of RAM, a 1.2 MB kernel, A20 off, read errors, and damaged or missing pieces.
- **Deliberate breakages:** 25, one at a time. 19 were caught at first. New tests for the `.bss` problem above and
  for the cylinder bits brought that to 21. The other four are still missed:

| Removed | Why no test notices |
|---|---|
| Far jump at the top of stage 1 | Everything after it uses relative jumps, and the jump to stage 2 sets CS anyway. It's a safeguard for later edits. |
| Drive reset between retries in stage 1 | QEMU's drives don't need it. Real floppy drives do. |
| Reloading the GDT after a BIOS call | QEMU's BIOS leaves ours in place. Another BIOS might not. |
| Stopping CHS reads at the end of a track | QEMU's floppy happily reads on. Many real BIOSes return an error. |

So those four lines rest on documentation and habit, not on a test.

## Not covered

- **UEFI.** Modern PCs start this way: the firmware itself loads a program from a FAT partition, already in 64-bit mode.
- **File systems.** The kernel's place on the disk is written into stage 2's header. GRUB would look up a file by name.
- **64-bit kernels and paging.** Long mode needs page tables. The
  [Rust OS project](../2026-12-01-rust-os-kernel/) in this repo does that part.
- **Exceptions.** There is no interrupt table in 32-bit mode, so a crash there resets the machine.
- **Tampering.** The CRC finds accidental damage only. Secure Boot uses signatures.

**Ideas to try next:** read the kernel from a FAT12 floppy by file name, show a menu with two kernels, or set a
graphics mode through `bios_int(0x10, ...)` and pass the framebuffer to the kernel.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Built after the idea of [Write a Bootloader in C](http://3zanders.co.uk/2017/10/13/writing-a-bootloader/) from 3zanders.co.uk.
