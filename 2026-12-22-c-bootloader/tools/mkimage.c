/* Host tool: puts stage 1, stage 2 and the kernel together into a bootable disk image. */
#include "../loader/logic.h"
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum {
    SECTOR = 512,
    STAGE2_MAX = 0x8000,       /* 0x8000..0xFFFF, see stage2.ld */
    FLOPPY = 2880 * SECTOR,    /* the BIOS recognises a floppy by its size, so never go below 1.44 MB */
    S1_REMAINING = 436,        /* offsets in stage1.S */
    S1_SECTORS = 438,
    S1_SIGNATURE = 440,
    S1_PARTITION = 446,
    S2_HEADER = 4,             /* offset in entry.S */
    CMDLINE_MAX = 64,
};

static void die(const char *what)
{
    fprintf(stderr, "mkimage: %s\n", what);
    exit(1);
}

static uint8_t *slurp(const char *path, uint32_t *size, uint32_t max)
{
    FILE *f = fopen(path, "rb");
    if (!f) {
        perror(path);
        exit(1);
    }
    uint8_t *buf = calloc(1, (size_t)max + 1);
    if (!buf)
        die("out of memory");
    size_t n = fread(buf, 1, (size_t)max + 1, f);
    if (ferror(f) || n == 0 || n > max) {
        fprintf(stderr, "mkimage: %s is unreadable, empty or larger than %u bytes\n", path, max);
        exit(1);
    }
    fclose(f);
    *size = (uint32_t)n;
    return buf;
}

static void put16(uint8_t *p, uint32_t v) { p[0] = (uint8_t)v, p[1] = (uint8_t)(v >> 8); }
static void put32(uint8_t *p, uint32_t v) { put16(p, v), put16(p + 2, v >> 16); }

int main(int argc, char **argv)
{
    if (argc != 5 && argc != 6) {
        fprintf(stderr, "usage: %s STAGE1 STAGE2 KERNEL OUTPUT [COMMAND LINE]\n", argv[0]);
        return 2;
    }
    uint32_t s1_size, s2_size, k_size;
    uint8_t *s1 = slurp(argv[1], &s1_size, SECTOR);
    uint8_t *s2 = slurp(argv[2], &s2_size, STAGE2_MAX);
    uint8_t *kernel = slurp(argv[3], &k_size, 8 << 20);
    const char *cmdline = argc == 6 ? argv[5] : "";

    if (s1_size != SECTOR || s1[510] != 0x55 || s1[511] != 0xAA)
        die("stage 1 is not a boot sector");
    if (s2_size < S2_HEADER + 84 || memcmp(s2 + S2_HEADER, "BLD2", 4))
        die("stage 2 has no header");
    if (strlen(cmdline) >= CMDLINE_MAX)
        die("command line too long (63 bytes at most)");

    uint32_t s2_sectors = (s2_size + SECTOR - 1) / SECTOR, k_sectors = (k_size + SECTOR - 1) / SECTOR;
    uint32_t k_lba = 1 + s2_sectors;
    size_t total = (size_t)(k_lba + k_sectors) * SECTOR;
    /* Above floppy size, round up to whole MiB. */
    total = total <= FLOPPY ? FLOPPY : (total + (1 << 20) - 1) & ~(size_t)((1 << 20) - 1);

    uint8_t *h = s2 + S2_HEADER;
    put32(h + 4, k_lba);
    put32(h + 8, k_size);
    put32(h + 12, crc32(kernel, k_size));
    put16(h + 16, 0);
    memcpy(h + 20, cmdline, strlen(cmdline) + 1);
    uint32_t sum = 0;
    for (uint32_t i = 0; i < s2_sectors * SECTOR; i += 2)
        sum += s2[i] | (uint32_t)s2[i + 1] << 8;
    put16(h + 16, -sum); /* now all words add up to 0 */

    put16(s1 + S1_REMAINING, s2_sectors);
    put16(s1 + S1_SECTORS, s2_sectors);
    put32(s1 + S1_SIGNATURE, crc32(kernel, k_size));
    /* Some BIOSes only boot a USB disk that has an active partition. Type 0xDA is "raw data". */
    uint8_t *p = s1 + S1_PARTITION;
    p[0] = 0x80;
    memcpy(p + 1, "\xFE\xFF\xFF\xDA\xFE\xFF\xFF", 7); /* CHS fields say "use the LBA fields" */
    put32(p + 8, 1);
    put32(p + 12, (uint32_t)(total / SECTOR - 1));

    uint8_t *img = calloc(1, total);
    if (!img)
        die("out of memory");
    memcpy(img, s1, SECTOR);
    memcpy(img + SECTOR, s2, s2_size);
    memcpy(img + (size_t)k_lba * SECTOR, kernel, k_size);

    FILE *f = fopen(argv[4], "wb");
    if (!f || fwrite(img, 1, total, f) != total || fclose(f)) {
        perror(argv[4]);
        return 1;
    }
    printf("%s: stage 2 in %u sectors, kernel (%u bytes) at sector %u, image %zu KiB\n", argv[4], s2_sectors,
           k_size, k_lba, total / 1024);
    free(s1), free(s2), free(kernel), free(img);
    return 0;
}
