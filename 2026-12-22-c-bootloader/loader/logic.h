/* The parts of the loader that don't touch hardware, so the unit tests can run them on the host. */
#pragma once
#include "../common/bootinfo.h"
#include <stdbool.h>
#include <stddef.h>

uint32_t crc32(const void *data, size_t len);

struct chs {
    uint32_t cylinder, head, sector;
};
/* False if the sector is out of reach of the BIOS CHS call (cylinder 1023 is the last). */
bool lba_to_chs(uint32_t lba, uint32_t sectors_per_track, uint32_t heads, struct chs *out);
/* CX for int 13h: cylinder bits 0-7 in CH, bits 8-9 in the top of CL, sector in the rest of CL. */
uint16_t chs_cx(const struct chs *c);

#define MAX_RANGES 64
/* Sorts the BIOS map, resolves overlaps (the more restrictive type wins) and merges neighbours.
 * Returns the number of ranges written to out, or -1 if they don't fit in max. */
int memmap_clean(const struct mem_range *in, int n, struct mem_range *out, int max);
/* True if every byte of [base, base + len) is usable RAM. Needs a cleaned map. */
bool memmap_usable(const struct mem_range *map, int n, uint64_t base, uint64_t len);

struct elf_result {
    uint32_t entry, start, end; /* start/end: physical memory taken by the segments */
};
/* Checks a whole ELF32 executable, then copies its segments to mem_base + physical address.
 * Segments must lie in usable RAM within [low, high). Returns NULL, or what is wrong with the file.
 * Nothing is written unless every check passes. */
const char *elf_load(const uint8_t *file, uint32_t size, uint32_t low, uint32_t high,
                     const struct mem_range *map, int map_count, uintptr_t mem_base,
                     struct elf_result *out);
