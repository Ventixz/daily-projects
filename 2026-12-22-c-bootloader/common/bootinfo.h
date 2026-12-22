/* What the loader hands to the kernel: EAX = BOOT_MAGIC, EBX = address of a struct boot_info. */
#pragma once
#include <stdint.h>

#define BOOT_MAGIC 0xB007B007u

enum { MEM_USABLE = 1, MEM_RESERVED = 2, MEM_ACPI = 3, MEM_NVS = 4, MEM_BAD = 5 };

struct mem_range {
    uint64_t base, len;
    uint32_t type;
} __attribute__((packed));

/* All of this lives in the loader's memory (below 64 KiB). A kernel must copy it before reusing that. */
struct boot_info {
    uint32_t boot_drive;
    const char *cmdline;
    const struct mem_range *map; /* sorted, no overlaps */
    uint32_t map_count;
    uint32_t kernel_start, kernel_end;
};
