#define _GNU_SOURCE
#include "log.h"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdarg.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#define FUSE_USE_VERSION 31
#include <fuse.h>

static int log_fd = -1;
int log_in_session;

struct fuse_context *log_context(void)
{
    if (!log_in_session)
        return NULL;
    struct fuse_context *c = fuse_get_context();
    return c && c->fuse ? c : NULL;
}

/* Worst case every byte becomes \xHH (4 bytes), plus two quotes. */
#define Q_MAX (PATH_MAX * 4 + 3)
#define LINE_MAX_BYTES (Q_MAX * 2 + 512)

int log_open(const char *path)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC, 0644);
    if (fd < 0)
        return -errno;
    log_set_fd(fd);
    return 0;
}

void log_set_fd(int fd)
{
    log_fd = fd;
}

void log_close(void)
{
    if (log_fd >= 0)
        close(log_fd);
    log_fd = -1;
}

size_t log_escape(char *out, size_t outsz, const char *s, size_t n)
{
    static const char hex[] = "0123456789abcdef";
    size_t o = 0;
    if (outsz == 0)
        return 0;
    for (size_t i = 0; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        char tmp[4];
        size_t k = 0;
        switch (c) {
        case '\n': tmp[k++] = '\\'; tmp[k++] = 'n'; break;
        case '\t': tmp[k++] = '\\'; tmp[k++] = 't'; break;
        case '\r': tmp[k++] = '\\'; tmp[k++] = 'r'; break;
        case '"':  tmp[k++] = '\\'; tmp[k++] = '"'; break;
        case '\\': tmp[k++] = '\\'; tmp[k++] = '\\'; break;
        default:
            if (c >= 0x20 && c < 0x7f) {
                tmp[k++] = (char)c;
            } else {
                tmp[k++] = '\\';
                tmp[k++] = 'x';
                tmp[k++] = hex[c >> 4];
                tmp[k++] = hex[c & 15];
            }
        }
        if (o + k >= outsz)
            break;
        memcpy(out + o, tmp, k);
        o += k;
    }
    out[o] = '\0';
    return o;
}

static const char *quote_into_slot(const char *s, size_t n)
{
    static __thread char slots[Q_SLOTS][Q_MAX];
    static __thread unsigned next;
    char *buf = slots[next++ % Q_SLOTS];
    if (!s)
        return "NULL";
    buf[0] = '"';
    size_t len = log_escape(buf + 1, Q_MAX - 2, s, n);
    buf[1 + len] = '"';
    buf[2 + len] = '\0';
    return buf;
}

const char *q(const char *s)
{
    return quote_into_slot(s, s ? strlen(s) : 0);
}

const char *qn(const char *s, size_t n)
{
    return quote_into_slot(s, n);
}

static size_t timestamp(char *buf, size_t sz)
{
    struct timespec ts;
    struct tm tm;
    clock_gettime(CLOCK_REALTIME, &ts);
    gmtime_r(&ts.tv_sec, &tm);
    size_t n = strftime(buf, sz, "%Y-%m-%dT%H:%M:%S", &tm);
    n += (size_t)snprintf(buf + n, sz - n, ".%06ldZ", ts.tv_nsec / 1000);
    return n;
}

/* One write(2) per line. On Linux an O_APPEND write to a regular file holds
 * the inode lock for the whole write, so concurrent lines don't interleave. */
static void emit(char *line, size_t n)
{
    if (log_fd < 0)
        return;
    if (n >= LINE_MAX_BYTES - 1)
        n = LINE_MAX_BYTES - 2;
    line[n++] = '\n';
    ssize_t w;
    do {
        w = write(log_fd, line, n);
    } while (w < 0 && errno == EINTR);
}

static size_t clampadd(size_t n, int r, size_t cap)
{
    if (r < 0)
        return n;
    n += (size_t)r;
    return n >= cap ? cap - 1 : n;
}

void log_call(long long ret, const char *fmt, ...)
{
    static __thread char line[LINE_MAX_BYTES];
    int saved = errno;
    if (log_fd < 0)
        return;

    size_t n = timestamp(line, sizeof line);
    struct fuse_context *ctx = log_context();
    if (ctx)
        n = clampadd(n, snprintf(line + n, sizeof line - n, " [pid %d uid %u] ",
                                 (int)ctx->pid, (unsigned)ctx->uid), sizeof line);
    else
        n = clampadd(n, snprintf(line + n, sizeof line - n, " [internal] "), sizeof line);

    va_list ap;
    va_start(ap, fmt);
    n = clampadd(n, vsnprintf(line + n, sizeof line - n, fmt, ap), sizeof line);
    va_end(ap);

    if (ret >= 0) {
        n = clampadd(n, snprintf(line + n, sizeof line - n, " = %lld", ret), sizeof line);
    } else {
        const char *name = strerrorname_np((int)-ret);
        if (name)
            n = clampadd(n, snprintf(line + n, sizeof line - n, " = -%s", name), sizeof line);
        else
            n = clampadd(n, snprintf(line + n, sizeof line - n, " = %lld", ret), sizeof line);
    }
    emit(line, n);
    errno = saved;
}

void log_note(const char *fmt, ...)
{
    static __thread char line[LINE_MAX_BYTES];
    int saved = errno;
    if (log_fd < 0)
        return;
    size_t n = timestamp(line, sizeof line);
    line[n++] = ' ';
    va_list ap;
    va_start(ap, fmt);
    n = clampadd(n, vsnprintf(line + n, sizeof line - n, fmt, ap), sizeof line);
    va_end(ap);
    emit(line, n);
    errno = saved;
}
