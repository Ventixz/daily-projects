CC      ?= gcc
QEMU    ?= qemu-system-i386
CMDLINE ?= hello=world
B       := build
WARN    := -std=c11 -Wall -Wextra -Wshadow -Wmissing-prototypes -Werror
# Freestanding 32-bit code: no C library, no SSE (nobody has enabled it), no stack protector or CET.
# min-pagesize=0 tells GCC that low addresses such as 0x450 are real memory here.
BARE    := $(WARN) -m32 -march=i386 -Os -ffreestanding -fno-pic -fno-stack-protector -fcf-protection=none \
           -fno-asynchronous-unwind-tables -mgeneral-regs-only --param=min-pagesize=0
LD32    := ld -m elf_i386 -nostdlib -z noexecstack --no-warn-rwx-segments
HDRS    := $(wildcard common/*.h loader/*.h)
LOADER  := boot/entry.S loader/loader.c loader/logic.c common/console.c common/mem.c
KERNEL  := kernel/start.S kernel/kernel.c common/console.c common/mem.c

all: $(B)/boot.img

$(B)/stage1.bin: boot/stage1.S
	@mkdir -p $(B)
	$(CC) -m32 -c $< -o $(B)/stage1.o
	$(LD32) -Ttext=0x7C00 --oformat binary $(B)/stage1.o -o $@

$(B)/chain.bin: tests/chain.S
	@mkdir -p $(B)
	$(CC) -m32 -c $< -o $(B)/chain.o
	$(LD32) -Ttext=0x600 --oformat binary $(B)/chain.o -o $@

# $(call bare,objdir,sources,extra flags): compiles each source for the target
bare = @mkdir -p $(1); for s in $(2); do $(CC) $(BARE) $(3) -c $$s -o $(1)/$$(basename $$s).o || exit 1; done
objs = $(patsubst %,$(1)/%.o,$(notdir $(2)))

# stage2.bin is the real one; stage2-a20-N.bin start with the A20 line switched off (tests only)
$(B)/stage2.bin $(B)/stage2-a20-1.bin $(B)/stage2-a20-2.bin $(B)/stage2-a20-3.bin: $(LOADER) $(HDRS) boot/stage2.ld
	$(call bare,$(@:.bin=),$(LOADER),$(patsubst stage2-a20-%.bin,-DTEST_A20_OFF=%,$(filter-out stage2.bin,$(@F))))
	$(LD32) -T boot/stage2.ld $(call objs,$(@:.bin=),$(LOADER)) -o $(@:.bin=.elf)
	objcopy -O binary $(@:.bin=.elf) $@

$(B)/kernel.elf $(B)/kernel-big.elf: $(KERNEL) $(HDRS) kernel/kernel.ld
	$(call bare,$(@:.elf=),$(KERNEL),$(if $(findstring big,$@),-DKERNEL_PADDING=1200000))
	$(LD32) -T kernel/kernel.ld $(call objs,$(@:.elf=),$(KERNEL)) -o $@

$(B)/mkimage: tools/mkimage.c loader/logic.c $(HDRS)
	@mkdir -p $(B)
	$(CC) $(WARN) -O2 tools/mkimage.c loader/logic.c -o $@

$(B)/boot.img: $(B)/stage1.bin $(B)/stage2.bin $(B)/kernel.elf $(B)/mkimage FORCE  # always remade: CMDLINE may have changed
	$(B)/mkimage $(B)/stage1.bin $(B)/stage2.bin $(B)/kernel.elf $@ "$(CMDLINE)"

$(B)/unit: tests/unit.c loader/logic.c $(HDRS)
	@mkdir -p $(B)
	$(CC) $(WARN) -g -O1 -fsanitize=address,undefined -fno-sanitize-recover tests/unit.c loader/logic.c -o $@

run: $(B)/boot.img                  # Ctrl-A X quits
	$(QEMU) -drive file=$<,format=raw -nographic

run-window: $(B)/boot.img
	$(QEMU) -drive file=$<,format=raw

unit: $(B)/unit
	$(B)/unit

boot-test: $(B)/boot.img $(B)/kernel-big.elf $(B)/stage2-a20-1.bin $(B)/stage2-a20-2.bin $(B)/stage2-a20-3.bin $(B)/chain.bin
	QEMU=$(QEMU) python3 tests/boot_test.py

test: unit boot-test

clean:
	rm -rf $(B)

FORCE:
.PHONY: all run run-window unit boot-test test clean
