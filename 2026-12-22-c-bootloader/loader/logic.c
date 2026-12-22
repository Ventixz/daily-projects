#include "logic.h"
#include "../common/mem.h"

uint32_t crc32(const void *data, size_t len)
{
    const uint8_t *p = data;
    uint32_t crc = ~0u;
    while (len--) {
        crc ^= *p++;
        for (int i = 0; i < 8; i++)
            crc = (crc >> 1) ^ (0xEDB88320u & -(crc & 1));
    }
    return ~crc;
}

bool lba_to_chs(uint32_t lba, uint32_t spt, uint32_t heads, struct chs *out)
{
    if (!spt || !heads)
        return false;
    out->sector = lba % spt + 1;
    out->head = lba / spt % heads;
    out->cylinder = lba / spt / heads;
    return out->cylinder < 1024;
}

uint16_t chs_cx(const struct chs *c)
{
    return (uint16_t)((c->cylinder & 0xFF) << 8 | (c->cylinder >> 8) << 6 | c->sector);
}

/* ---- memory map ---- */

/* Types we don't know count as reserved. */
static int strictness(uint32_t type)
{
    switch (type) {
    case MEM_USABLE: return 1;
    case MEM_ACPI: return 2;
    case MEM_NVS: return 3;
    case MEM_BAD: return 5;
    default: return 4;
    }
}

static uint64_t range_end(const struct mem_range *r)
{
    return r->len > UINT64_MAX - r->base ? UINT64_MAX : r->base + r->len;
}

int memmap_clean(const struct mem_range *in, int n, struct mem_range *out, int max)
{
    uint64_t edge[2 * MAX_RANGES];
    int edges = 0, count = 0;

    if (n > MAX_RANGES)
        return -1;
    for (int i = 0; i < n; i++) {
        if (!in[i].len)
            continue;
        edge[edges++] = in[i].base;
        edge[edges++] = range_end(&in[i]);
    }
    for (int i = 1; i < edges; i++) { /* insertion sort */
        uint64_t v = edge[i];
        int j = i;
        for (; j && edge[j - 1] > v; j--)
            edge[j] = edge[j - 1];
        edge[j] = v;
    }
    /* Between two neighbouring edges nothing changes, so one type fits each piece. */
    for (int i = 0; i + 1 < edges; i++) {
        uint64_t from = edge[i], to = edge[i + 1];
        uint32_t type = 0;
        if (from == to)
            continue;
        for (int k = 0; k < n; k++)
            if (in[k].len && in[k].base <= from && range_end(&in[k]) >= to &&
                (!type || strictness(in[k].type) > strictness(type)))
                type = in[k].type;
        if (!type)
            continue; /* a hole */
        if (count && out[count - 1].type == type && range_end(&out[count - 1]) == from) {
            out[count - 1].len += to - from;
            continue;
        }
        if (count == max)
            return -1;
        out[count++] = (struct mem_range){from, to - from, type};
    }
    return count;
}

bool memmap_usable(const struct mem_range *map, int n, uint64_t base, uint64_t len)
{
    /* Neighbours of the same type are merged, so the range has to fit inside a single entry. */
    for (int i = 0; i < n; i++)
        if (map[i].type == MEM_USABLE && base >= map[i].base && base - map[i].base <= map[i].len &&
            len <= map[i].len - (base - map[i].base))
            return true;
    return false;
}

/* ---- ELF ---- */

struct elf_header {
    uint8_t ident[16];
    uint16_t type, machine;
    uint32_t version, entry, phoff, shoff, flags;
    uint16_t ehsize, phentsize, phnum, shentsize, shnum, shstrndx;
};

struct elf_segment {
    uint32_t type, offset, vaddr, paddr, filesz, memsz, flags, align;
};

enum { PT_LOAD = 1, PT_DYNAMIC = 2, PT_INTERP = 3, PF_X = 1, MAX_SEGMENTS = 16 };

const char *elf_load(const uint8_t *file, uint32_t size, uint32_t low, uint32_t high,
                     const struct mem_range *map, int map_count, uintptr_t mem_base,
                     struct elf_result *out)
{
    struct elf_header h;
    struct elf_segment seg[MAX_SEGMENTS];
    int n = 0;
    bool entry_ok = false;

    if (size < sizeof h)
        return "file too short";
    memcpy(&h, file, sizeof h);
    if (h.ident[0] != 0x7F || h.ident[1] != 'E' || h.ident[2] != 'L' || h.ident[3] != 'F')
        return "not an ELF file";
    if (h.ident[4] != 1 || h.ident[5] != 1 || h.machine != 3)
        return "not a 32-bit x86 ELF file";
    if (h.type != 2)
        return "not a fixed-address executable";
    if (h.phentsize != sizeof(struct elf_segment) || h.phoff > size ||
        h.phnum > (size - h.phoff) / sizeof(struct elf_segment))
        return "bad program headers";

    for (uint32_t i = 0; i < h.phnum; i++) {
        struct elf_segment s;
        memcpy(&s, file + h.phoff + i * sizeof s, sizeof s);
        if (s.type == PT_DYNAMIC || s.type == PT_INTERP)
            return "needs a dynamic linker";
        if (s.type != PT_LOAD || !s.memsz)
            continue;
        if (n == MAX_SEGMENTS)
            return "too many segments";
        /* Compare by subtracting: offset + filesz could wrap around 32 bits and look small. */
        if (s.filesz > s.memsz || s.offset > size || s.filesz > size - s.offset)
            return "segment outside the file";
        if (s.paddr < low || s.paddr >= high || s.memsz > high - s.paddr)
            return "segment at a forbidden address";
        if (!memmap_usable(map, map_count, s.paddr, s.memsz))
            return "segment not in usable RAM";
        for (int k = 0; k < n; k++)
            if (s.paddr < seg[k].paddr + seg[k].memsz && seg[k].paddr < s.paddr + s.memsz)
                return "segments overlap";
        /* Paging is off, so the kernel runs at its physical addresses. */
        if (s.paddr != s.vaddr)
            return "segment needs paging";
        if ((s.flags & PF_X) && h.entry >= s.paddr && h.entry - s.paddr < s.filesz)
            entry_ok = true;
        seg[n++] = s;
    }
    if (!n)
        return "nothing to load";
    if (!entry_ok)
        return "entry point not in code";

    out->entry = h.entry;
    out->start = UINT32_MAX;
    out->end = 0;
    for (int k = 0; k < n; k++) {
        uint8_t *dst = (uint8_t *)(mem_base + seg[k].paddr);
        memcpy(dst, file + seg[k].offset, seg[k].filesz);
        memset(dst + seg[k].filesz, 0, seg[k].memsz - seg[k].filesz);
        if (seg[k].paddr < out->start)
            out->start = seg[k].paddr;
        if (seg[k].paddr + seg[k].memsz > out->end)
            out->end = seg[k].paddr + seg[k].memsz;
    }
    return NULL;
}
