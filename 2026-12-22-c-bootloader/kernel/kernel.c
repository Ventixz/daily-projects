/* A small kernel to boot. It checks that the loader kept its promises, and shows what it was given. */
#include "../common/bootinfo.h"
#include "../common/console.h"
#include <stdbool.h>

#define QEMU_EXIT 0xF4 /* the isa-debug-exit device; QEMU exits with status (value << 1) | 1 */

static uint32_t in_data[3] = {0x11111111, 0x22222222, 0x33333333};
static uint32_t in_bss[5000];
#ifdef KERNEL_PADDING /* the tests build a kernel big enough to need many disk reads */
static const uint8_t padding[KERNEL_PADDING] = {[0] = 1, [KERNEL_PADDING - 1] = 2};
#endif

void kmain(uint32_t magic, const struct boot_info *info);

static bool has_word(const char *s, const char *word)
{
    while (*s) {
        const char *w = word;
        while (*w && *s == *w)
            s++, w++;
        if (!*w && (!*s || *s == ' '))
            return true;
        while (*s && *s != ' ')
            s++;
        while (*s == ' ')
            s++;
    }
    return false;
}

static const char *type_name(uint32_t t)
{
    switch (t) {
    case MEM_USABLE: return "usable";
    case MEM_ACPI: return "ACPI tables";
    case MEM_NVS: return "ACPI NVS";
    case MEM_BAD: return "bad";
    default: return "reserved";
    }
}

void kmain(uint32_t magic, const struct boot_info *info)
{
    uint32_t usable_kib = 0, dirty = 0;
    bool ok = magic == BOOT_MAGIC;

    console_init();
    print("\nkernel: hello from C, above 1 MiB\n");
    if (!ok) {
        print("kernel: wrong boot magic 0x%x\n", magic);
        return;
    }
    for (unsigned i = 0; i < sizeof in_bss / sizeof *in_bss; i++)
        dirty |= ((volatile uint32_t *)in_bss)[i];
    volatile uint32_t *d = in_data;
    bool data_ok = d[0] == 0x11111111 && d[1] == 0x22222222 && d[2] == 0x33333333;
#ifdef KERNEL_PADDING
    data_ok = data_ok && ((volatile const uint8_t *)padding)[KERNEL_PADDING - 1] == 2;
#endif
    ok = data_ok && !dirty;
    print("kernel: .data %s, .bss %s\n", data_ok ? "intact" : "WRONG", dirty ? "DIRTY" : "zeroed");
    print("kernel: boot drive 0x%x, command line \"%s\"\n", info->boot_drive, info->cmdline);
    for (uint32_t i = 0; i < info->map_count; i++) {
        const struct mem_range *r = &info->map[i];
        print("  %L-%L %s\n", r->base, r->base + r->len - 1, type_name(r->type));
        if (r->type == MEM_USABLE)
            usable_kib += (uint32_t)(r->len >> 10);
    }
    print("kernel: %u MiB usable\n", usable_kib >> 10);
    print("kernel: %s\n", ok ? "all checks passed" : "CHECKS FAILED");
    if (has_word(info->cmdline, "qemu-exit"))
        outb(QEMU_EXIT, ok ? 0x10 : 0x11);
}
