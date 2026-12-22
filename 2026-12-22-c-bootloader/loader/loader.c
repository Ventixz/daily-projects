/* Stage 2, C half: A20, memory map, read the kernel, check it, load it, jump to it. */
#include "../common/console.h"
#include "logic.h"
#include "../common/mem.h"

#define BOUNCE 0x10000u      /* the BIOS can only write below 1 MiB; reads land here first */
#define CHUNK 64u            /* sectors per read: 32 KiB, so one read never crosses a 64 KiB DMA boundary */
#define KERNEL_LOW 0x100000u /* 1 MiB */
#define STAGING 0x1000000u   /* 16 MiB: the kernel file goes here, its segments go below it */
#define KERNEL_MAX_SIZE 0x800000u

struct bios_regs {
    uint32_t eax, ebx, ecx, edx, esi, edi, ebp;
    uint16_t ds, es;
    uint32_t flags;
};
enum { CARRY = 1 };

struct stage2_header {
    uint32_t magic, kernel_lba, kernel_size, kernel_crc;
    uint16_t checksum_fix, reserved;
    char cmdline[64];
};
_Static_assert(sizeof(struct stage2_header) == 84, "must match entry.S and mkimage.c");
_Static_assert(sizeof(struct bios_regs) == 36, "must match entry.S");

extern struct stage2_header header;
extern uint32_t boot_drive;
void bios_int(uint8_t number, struct bios_regs *regs);
void enter_kernel(uint32_t entry, uint32_t magic, const struct boot_info *info) __attribute__((noreturn));
void loader_main(void);

static __attribute__((noreturn)) void die(const char *what, const char *why)
{
    print("loader: %s%s%s\n", what, *why ? ": " : "", why);
    for (;;)
        __asm__ volatile("cli; hlt");
}

/* ---- A20 ---- */

/* With the A20 line off, address bit 20 is forced to 0 and 1 MiB + x is the same byte as x. */
static bool a20_on(void)
{
    volatile uint32_t *low = (volatile uint32_t *)0x600, *high = (volatile uint32_t *)0x100600;
    uint32_t saved_low = *low, saved_high = *high;
    *low = 0x12345678;
    *high = 0x9ABCDEF0;
    bool on = *low == 0x12345678;
    *high = saved_high;
    *low = saved_low;
    return on;
}

static bool a20_wait(void)
{
    for (int i = 0; i < 10000; i++)
        if (a20_on())
            return true;
    return false;
}

static void kbc_wait(void)
{
    for (int i = 0; i < 100000 && (inb(0x64) & 2); i++)
        ;
}

static void a20_enable(void)
{
#ifdef TEST_A20_OFF /* QEMU starts with A20 on; the tests use this to see each method work */
    outb(0x92, inb(0x92) & ~3);
    print("test: A20 is %s\n", a20_on() ? "on" : "off");
#else
#define TEST_A20_OFF 0
#endif
    if (a20_on()) {
        print("A20: already on\n");
        return;
    }
    if (TEST_A20_OFF < 2) {
        struct bios_regs r = {.eax = 0x2401};
        bios_int(0x15, &r);
        if (a20_wait()) {
            print("A20: enabled by the BIOS\n");
            return;
        }
    }
    if (TEST_A20_OFF < 3) {
        kbc_wait();
        outb(0x64, 0xD1); /* the next byte goes to the keyboard controller's output port */
        kbc_wait();
        outb(0x60, 0xDF); /* bit 1: A20 on; bit 0 must stay 1, 0 resets the machine */
        kbc_wait();
        if (a20_wait()) {
            print("A20: enabled by the keyboard controller\n");
            return;
        }
    }
    outb(0x92, (inb(0x92) | 2) & ~1); /* here too, bit 0 is a reset */
    if (!a20_wait())
        die("can't enable the A20 line", "");
    print("A20: enabled by port 0x92\n");
}

/* ---- memory map ---- */

static struct mem_range map[MAX_RANGES];
static int map_count;

static void read_memory_map(void)
{
    static struct mem_range raw[MAX_RANGES];
    static struct {
        struct mem_range range;
        uint32_t attributes;
    } __attribute__((packed)) entry;
    int n = 0;
    struct bios_regs r = {0};

    /* A normal list ends with EBX = 0. The limit is for a BIOS that never says so. */
    for (int calls = 0; calls < 4 * MAX_RANGES; calls++) {
        entry.attributes = 1; /* old BIOSes return 20 bytes and leave this alone */
        r.eax = 0xE820;
        r.edx = 0x534D4150; /* "SMAP" */
        r.ecx = sizeof entry;
        r.edi = (uint32_t)&entry;
        r.es = r.ds = 0;
        bios_int(0x15, &r);
        /* Carry on the first call: not supported. Carry later: some BIOSes end the list that way. */
        if ((r.flags & CARRY) || r.eax != 0x534D4150)
            break;
        if (n == MAX_RANGES)
            die("BIOS memory map too long", "");
        if (r.ecx >= 20 && (entry.attributes & 1))
            raw[n++] = entry.range;
        if (!r.ebx)
            break;
    }
    if (!n)
        die("no memory map from the BIOS", "");
    map_count = memmap_clean(raw, n, map, MAX_RANGES);
    if (map_count < 0)
        die("BIOS memory map too long", "");
}

/* ---- disk ---- */

static struct {
    bool lba;
    uint32_t spt, heads;
} disk;

static void disk_init(void)
{
    struct bios_regs r = {.eax = 0x4100, .ebx = 0x55AA, .edx = boot_drive};
    bios_int(0x13, &r);
    if (!(r.flags & CARRY) && (r.ebx & 0xFFFF) == 0xAA55 && (r.ecx & 1)) {
        disk.lba = true;
        print("disk: drive 0x%x, LBA reads\n", boot_drive);
        return;
    }
    r = (struct bios_regs){.eax = 0x0800, .edx = boot_drive};
    bios_int(0x13, &r);
    disk.spt = r.ecx & 0x3F;
    disk.heads = ((r.edx >> 8) & 0xFF) + 1;
    if ((r.flags & CARRY) || !disk.spt)
        die("can't read the disk geometry", "");
    print("disk: drive 0x%x, CHS reads, %u sectors per track, %u heads\n", boot_drive, disk.spt,
          disk.heads);
}

/* One BIOS call into the bounce buffer. */
static bool read_once(uint32_t lba, uint32_t count)
{
    static struct {
        uint8_t size, zero;
        uint16_t count, offset, segment;
        uint64_t lba;
    } __attribute__((packed)) dap;
    struct bios_regs r = {.edx = boot_drive};

    if (disk.lba) {
        dap.size = sizeof dap;
        dap.count = (uint16_t)count;
        dap.offset = 0;
        dap.segment = BOUNCE >> 4;
        dap.lba = lba;
        r.eax = 0x4200;
        r.esi = (uint32_t)&dap;
    } else {
        struct chs c;
        if (!lba_to_chs(lba, disk.spt, disk.heads, &c))
            die("kernel is beyond cylinder 1023", "");
        r.eax = 0x0200 | count;
        r.ecx = chs_cx(&c);
        r.edx |= c.head << 8;
        r.es = BOUNCE >> 4;
    }
    bios_int(0x13, &r);
    return !(r.flags & CARRY);
}

static void read_sectors(uint32_t lba, uint32_t count, uint8_t *dst)
{
    while (count) {
        uint32_t n = count < CHUNK ? count : CHUNK;
        if (!disk.lba && n > disk.spt - lba % disk.spt)
            n = disk.spt - lba % disk.spt; /* a CHS read must stay on one track */
        for (int tries = 4; !read_once(lba, n);) {
            struct bios_regs r = {.edx = boot_drive};
            bios_int(0x13, &r); /* reset */
            if (!--tries) {
                print("loader: disk read error near sector %u\n", lba);
                die("can't read the kernel", "");
            }
            print("disk: retrying at sector %u\n", lba);
        }
        memcpy(dst, (const void *)BOUNCE, n * 512);
        dst += n * 512;
        lba += n;
        count -= n;
    }
}

void loader_main(void)
{
    static struct boot_info info;
    struct elf_result kernel;
    uint8_t *file = (uint8_t *)STAGING;
    uint32_t size = header.kernel_size;

    console_init();
    print("loader: stage 2 running in 32-bit protected mode\n");
    a20_enable();
    read_memory_map();
    disk_init();

    if (!size || size > KERNEL_MAX_SIZE)
        die("bad kernel size in the header", "");
    if (!memmap_usable(map, map_count, STAGING, (size + 511) & ~511u))
        die("not enough memory", "need RAM at 16 MiB to hold the kernel file");
    read_sectors(header.kernel_lba, (size + 511) / 512, file);
    if (crc32(file, size) != header.kernel_crc)
        die("kernel is damaged", "CRC-32 mismatch");
    print("kernel: %u bytes from sector %u, CRC-32 %X ok\n", size, header.kernel_lba, header.kernel_crc);

    const char *problem = elf_load(file, size, KERNEL_LOW, STAGING, map, map_count, 0, &kernel);
    if (problem)
        die("can't load the kernel", problem);
    print("kernel: loaded at 0x%x-0x%x, entry 0x%x\n", kernel.start, kernel.end, kernel.entry);

    info = (struct boot_info){boot_drive, header.cmdline, map, (uint32_t)map_count, kernel.start, kernel.end};
    enter_kernel(kernel.entry, BOOT_MAGIC, &info);
}
