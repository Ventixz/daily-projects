/* Host tests for loader/logic.c. Built with AddressSanitizer and UBSan. */
#include "../loader/logic.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static int checks, failures;
#define CHECK(c) (checks++, (c) ? (void)0 : (failures++, (void)printf("%s:%d: %s\n", __FILE__, __LINE__, #c)))

static void test_crc(void)
{
    CHECK(crc32("123456789", 9) == 0xCBF43926); /* the standard check value */
    CHECK(crc32("", 0) == 0);
}

static void test_chs(void)
{
    struct chs c;
    CHECK(lba_to_chs(0, 18, 2, &c) && c.cylinder == 0 && c.head == 0 && c.sector == 1);
    CHECK(lba_to_chs(17, 18, 2, &c) && c.cylinder == 0 && c.head == 0 && c.sector == 18);
    CHECK(lba_to_chs(18, 18, 2, &c) && c.cylinder == 0 && c.head == 1 && c.sector == 1);
    CHECK(lba_to_chs(36, 18, 2, &c) && c.cylinder == 1 && c.head == 0 && c.sector == 1);
    CHECK(lba_to_chs(2879, 18, 2, &c) && c.cylinder == 79 && c.head == 1 && c.sector == 18);
    CHECK(lba_to_chs(1024 * 255 * 63 - 1, 63, 255, &c) && c.cylinder == 1023);
    CHECK(!lba_to_chs(1024 * 255 * 63, 63, 255, &c));
    c = (struct chs){.cylinder = 0x123, .sector = 5};
    CHECK(chs_cx(&c) == 0x2345);
    c = (struct chs){.cylinder = 1023, .sector = 63};
    CHECK(chs_cx(&c) == 0xFFFF);
    CHECK(!lba_to_chs(5, 0, 2, &c) && !lba_to_chs(5, 18, 0, &c));
}

static bool same(const struct mem_range *r, uint64_t base, uint64_t end, uint32_t type)
{
    return r->base == base && r->base + r->len == end && r->type == type;
}

static void test_memmap(void)
{
    struct mem_range out[MAX_RANGES];

    /* unsorted, with neighbours to merge, an empty entry and a hole */
    struct mem_range a[] = {{0x2000, 0x1000, 1}, {0, 0x1000, 1}, {0x9000, 0, 2}, {0x1000, 0x1000, 1}, {0x5000, 0x1000, 2}};
    CHECK(memmap_clean(a, 5, out, MAX_RANGES) == 2);
    CHECK(same(&out[0], 0, 0x3000, 1) && same(&out[1], 0x5000, 0x6000, 2));

    /* reserved memory punches a hole in usable memory, whichever comes first */
    struct mem_range b[] = {{0, 0x10000, 1}, {0x4000, 0x1000, 2}};
    struct mem_range b2[] = {{0x4000, 0x1000, 2}, {0, 0x10000, 1}};
    for (int i = 0; i < 2; i++) {
        CHECK(memmap_clean(i ? b2 : b, 2, out, MAX_RANGES) == 3);
        CHECK(same(&out[0], 0, 0x4000, 1) && same(&out[1], 0x4000, 0x5000, 2) && same(&out[2], 0x5000, 0x10000, 1));
        CHECK(memmap_usable(out, 3, 0, 0x4000));
        CHECK(!memmap_usable(out, 3, 0, 0x4001));
        CHECK(!memmap_usable(out, 3, 0x3FFF, 0x2000));
        CHECK(memmap_usable(out, 3, 0x5000, 0xB000));
        CHECK(!memmap_usable(out, 3, 0x4800, 1));
        CHECK(!memmap_usable(out, 3, 0x5000, UINT64_MAX)); /* base + len wraps */
    }

    /* partial overlap; an unknown type (12) beats usable and ACPI, bad memory beats everything */
    struct mem_range c[] = {{0, 0x3000, 1}, {0x2000, 0x3000, 12}, {0x4000, 0x2000, 3}, {0x2800, 0x100, 5}};
    CHECK(memmap_clean(c, 4, out, MAX_RANGES) == 5);
    CHECK(same(&out[0], 0, 0x2000, 1) && same(&out[1], 0x2000, 0x2800, 12) && same(&out[2], 0x2800, 0x2900, 5));
    CHECK(same(&out[3], 0x2900, 0x5000, 12) && same(&out[4], 0x5000, 0x6000, 3));

    /* a range running past 2^64 is cut there */
    struct mem_range d[] = {{UINT64_MAX - 0xFFF, 0x5000, 2}};
    CHECK(memmap_clean(d, 1, out, MAX_RANGES) == 1 && out[0].len == 0xFFF);

    CHECK(memmap_clean(b, 2, out, 2) == -1);
    CHECK(memmap_clean(a, MAX_RANGES + 1, out, MAX_RANGES) == -1);
    CHECK(memmap_clean(a, 0, out, MAX_RANGES) == 0);

    /* random maps against a byte-by-byte model */
    static const int rank[] = {0, 1, 4, 2, 3, 5};
    srand(1);
    for (int round = 0; round < 3000; round++) {
        struct mem_range in[6];
        uint8_t model[64] = {0};
        int n = rand() % 7, bad = 0;
        for (int i = 0; i < n; i++) {
            in[i] = (struct mem_range){(uint64_t)(rand() % 40), (uint64_t)(rand() % 20), (uint32_t)(rand() % 5 + 1)};
            for (uint64_t k = in[i].base; k < in[i].base + in[i].len; k++)
                if (rank[in[i].type] > rank[model[k]])
                    model[k] = (uint8_t)in[i].type;
        }
        int m = memmap_clean(in, n, out, MAX_RANGES);
        for (uint64_t k = 0; k < 64; k++) {
            uint32_t type = 0;
            for (int i = 0; i < m; i++)
                if (k >= out[i].base && k - out[i].base < out[i].len)
                    type = out[i].type;
            bad += type != model[k];
            bad += memmap_usable(out, m, k, 1) != (model[k] == 1);
        }
        for (int i = 1; i < m; i++) {
            uint64_t end = out[i - 1].base + out[i - 1].len;
            bad += end > out[i].base || (end == out[i].base && out[i - 1].type == out[i].type);
        }
        CHECK(m >= 0 && !bad);
    }
}

/* A well-formed two-segment file: 52-byte header, 3 program headers, then contents. */
enum { LOW = 0x100000, HIGH = 0x110000, FILE_SIZE = 0x300, PH = 52, PHSIZE = 32 };
static const struct mem_range ram[] = {{0, 0xA0000, 1}, {LOW, 0xF000, 1}, {LOW + 0xF000, 0x1000, 2}};
static uint8_t file[FILE_SIZE], memory[HIGH - LOW];

static void put(uint32_t at, uint32_t v, int bytes)
{
    for (int i = 0; i < bytes; i++)
        file[at + (uint32_t)i] = (uint8_t)(v >> (8 * i));
}

static void segment(int i, uint32_t type, uint32_t off, uint32_t addr, uint32_t filesz, uint32_t memsz, uint32_t flags)
{
    uint32_t f[] = {type, off, addr, addr, filesz, memsz, flags, 4096};
    for (int k = 0; k < 8; k++)
        put((uint32_t)(PH + i * PHSIZE + k * 4), f[k], 4);
}

static void good_file(void)
{
    for (uint32_t i = 0; i < FILE_SIZE; i++)
        file[i] = (uint8_t)(i * 7 + 1);
    memset(file, 0, PH + 3 * PHSIZE);
    memcpy(file, "\x7F" "ELF\1\1\1", 7);
    put(16, 2, 2), put(18, 3, 2), put(20, 1, 4), put(24, LOW + 0x10, 4), put(28, PH, 4);
    put(40, 52, 2), put(42, PHSIZE, 2), put(44, 3, 2);
    segment(0, 1, 0x100, LOW, 0x80, 0x80, 5);
    segment(1, 1, 0x200, LOW + 0x1000, 0x40, 0x200, 6);
    segment(2, 0x6474E551, 0, 0, 0, 0, 6); /* PT_GNU_STACK: must be skipped */
    memset(memory, 0xEE, sizeof memory);
}

/* The size really is the allocation size, so AddressSanitizer sees any read past the end. */
static const char *load(uint32_t size, struct elf_result *r)
{
    uint8_t *copy = malloc(size ? size : 1);
    memcpy(copy, file, size);
    const char *e = elf_load(copy, size, LOW, HIGH, ram, 3, (uintptr_t)memory - LOW, r);
    free(copy);
    return e;
}

static bool untouched(void)
{
    for (size_t i = 0; i < sizeof memory; i++)
        if (memory[i] != 0xEE)
            return false;
    return true;
}

#define REFUSED(why) do { \
        struct elf_result r_; \
        const char *e_ = load(FILE_SIZE, &r_); \
        CHECK(e_ && !strcmp(e_, why)); \
        CHECK(untouched()); \
        good_file(); \
    } while (0)

static void test_elf(void)
{
    struct elf_result r;
    good_file();
    CHECK(load(FILE_SIZE, &r) == NULL);
    CHECK(r.entry == LOW + 0x10 && r.start == LOW && r.end == LOW + 0x1200);
    CHECK(!memcmp(memory, file + 0x100, 0x80) && memory[0x80] == 0xEE);
    CHECK(!memcmp(memory + 0x1000, file + 0x200, 0x40));
    int dirty = 0;
    for (int i = 0x1040; i < 0x1200; i++)
        dirty += memory[i] != 0; /* .bss, over memory that held 0xEE */
    CHECK(!dirty && memory[0x1200] == 0xEE);
    good_file();

    file[1] = 'X'; REFUSED("not an ELF file");
    file[4] = 2; REFUSED("not a 32-bit x86 ELF file");
    put(18, 62, 2); REFUSED("not a 32-bit x86 ELF file");
    put(16, 3, 2); REFUSED("not a fixed-address executable");
    put(28, 0xFFFFFFF0, 4); REFUSED("bad program headers");
    put(44, 0xFFFF, 2); REFUSED("bad program headers");
    put(42, 56, 2); REFUSED("bad program headers");
    put(44, 0, 2); REFUSED("nothing to load");
    segment(2, 2, 0, 0, 0, 0, 0); REFUSED("needs a dynamic linker");
    segment(1, 1, 0x200, LOW + 0x1000, 0x201, 0x200, 6); REFUSED("segment outside the file");
    segment(1, 1, 0x200, LOW + 0x1000, 0x101, 0x200, 6); REFUSED("segment outside the file");
    segment(1, 1, 0xFFFFFF00, LOW + 0x1000, 0x200, 0x200, 6); REFUSED("segment outside the file"); /* wraps */
    segment(1, 1, 0x200, 0x8000, 0x40, 0x200, 6); REFUSED("segment at a forbidden address"); /* over the loader */
    segment(1, 1, 0x200, HIGH - 0x100, 0x40, 0x200, 6); REFUSED("segment at a forbidden address");
    segment(1, 1, 0x200, LOW + 0x1000, 0x40, 0xFFFFF000, 6); REFUSED("segment at a forbidden address"); /* wraps */
    segment(1, 1, 0x200, LOW + 0xEF00, 0x40, 0x200, 6); REFUSED("segment not in usable RAM");
    segment(1, 1, 0x200, LOW + 0x7F, 0x40, 0x200, 6); REFUSED("segments overlap");
    put(PH + PHSIZE + 8, 0xC0101000, 4); REFUSED("segment needs paging");
    put(24, LOW + 0x80, 4); REFUSED("entry point not in code");
    put(24, LOW + 0x1000, 4); REFUSED("entry point not in code"); /* data isn't executable */

    segment(1, 1, 0x200, LOW + 0x80, 0x40, 0x200, 6); /* touching isn't overlapping */
    CHECK(load(FILE_SIZE, &r) == NULL && r.end == LOW + 0x280);
    good_file();

    for (uint32_t size = 0; size < 0x240; size++)
        CHECK(load(size, &r) != NULL); /* every truncation */
    CHECK(untouched());

    /* random damage: must never read or write out of bounds (ASan and the memory limits watch) */
    srand(2);
    for (int i = 0; i < 50000; i++) {
        good_file();
        for (int k = rand() % 4; k >= 0; k--)
            file[rand() % (PH + 3 * PHSIZE)] = (uint8_t)rand();
        const char *e = load(FILE_SIZE, &r);
        if (!e && (r.start < LOW || r.end > LOW + 0xF000 || r.entry < r.start || r.entry >= r.end))
            CHECK(!"accepted a bad file");
    }
}

int main(void)
{
    test_crc();
    test_chs();
    test_memmap();
    test_elf();
    printf("unit: %d checks, %d failed\n", checks, failures);
    return failures != 0;
}
