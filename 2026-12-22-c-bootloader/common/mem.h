#pragma once
#include <stddef.h>

/* The same prototypes as <string.h>, which freestanding builds may not have. */
void *memcpy(void *dst, const void *src, size_t n);
void *memset(void *dst, int c, size_t n);
