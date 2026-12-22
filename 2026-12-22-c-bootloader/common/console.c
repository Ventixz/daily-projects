/* Text output to the VGA screen and to COM1. The loader and the kernel each link a copy. */
#include "console.h"
#include <stdarg.h>

#define COLS 80
#define ROWS 25
#define COM1 0x3F8

static volatile uint16_t *const vga = (volatile uint16_t *)0xB8000;
/* The BIOS keeps its cursor here. Starting from it means we continue below what is on the screen, and
 * storing back means the next stage (or the BIOS) continues below us. */
static volatile uint8_t *const bios_col = (volatile uint8_t *)0x450;
static volatile uint8_t *const bios_row = (volatile uint8_t *)0x451;
static unsigned row, col;

static void newline(void)
{
    col = 0;
    if (++row < ROWS)
        return;
    row = ROWS - 1;
    for (unsigned i = 0; i < COLS * (ROWS - 1); i++)
        vga[i] = vga[i + COLS];
    for (unsigned i = COLS * (ROWS - 1); i < COLS * ROWS; i++)
        vga[i] = 0x0720;
}

static void serial(char c)
{
    /* Bounded, so a machine without a serial port doesn't hang here. */
    for (unsigned i = 0; i < 100000 && !(inb(COM1 + 5) & 0x20); i++)
        ;
    outb(COM1, (uint8_t)c);
}

static void put(char c)
{
    if (c == '\n') {
        serial('\r');
        serial('\n');
        newline();
        return;
    }
    serial(c);
    vga[row * COLS + col] = (uint16_t)(0x0700 | (uint8_t)c);
    if (++col == COLS)
        newline();
}

void console_init(void)
{
    outb(COM1 + 1, 0);    /* no interrupts */
    outb(COM1 + 3, 0x80); /* next two writes set the divisor */
    outb(COM1 + 0, 1);    /* 115200 baud */
    outb(COM1 + 1, 0);
    outb(COM1 + 3, 3);    /* 8 bits, no parity, 1 stop bit */
    outb(COM1 + 2, 7);    /* FIFO on and cleared */
    row = *bios_row < ROWS ? *bios_row : ROWS - 1;
    col = 0;
    if (*bios_col)
        newline();
}

static void hex(uint64_t v, int digits)
{
    while (digits-- > 0)
        put("0123456789abcdef"[(v >> (digits * 4)) & 15]);
}

void print(const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    for (; *fmt; fmt++) {
        if (*fmt != '%') {
            put(*fmt);
            continue;
        }
        switch (*++fmt) {
        case 's':
            for (const char *s = va_arg(ap, const char *); *s; s++)
                put(*s);
            break;
        case 'c': put((char)va_arg(ap, int)); break;
        case 'u': {
            char buf[10];
            int n = 0;
            uint32_t v = va_arg(ap, uint32_t);
            do
                buf[n++] = (char)('0' + v % 10);
            while (v /= 10);
            while (n)
                put(buf[--n]);
            break;
        }
        case 'x': {
            uint32_t v = va_arg(ap, uint32_t);
            int n = 1;
            while (n < 8 && v >> (n * 4))
                n++;
            hex(v, n);
            break;
        }
        case 'X': hex(va_arg(ap, uint32_t), 8); break;
        case 'L': hex(va_arg(ap, uint64_t), 16); break;
        default: put('%'); fmt--;
        }
    }
    va_end(ap);
    /* Hardware cursor, and the BIOS's copy of it. */
    unsigned pos = row * COLS + col;
    outb(0x3D4, 14);
    outb(0x3D5, (uint8_t)(pos >> 8));
    outb(0x3D4, 15);
    outb(0x3D5, (uint8_t)pos);
    *bios_col = (uint8_t)col;
    *bios_row = (uint8_t)row;
}
