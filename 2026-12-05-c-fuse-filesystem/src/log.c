/* log.c - the "Big Brother" part: one line per request, with backing paths. */
#include "bbfs.h"

#include <stdarg.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

static FILE *log_fp;
static int log_stderr;
static char root[PATH_MAX];
static size_t root_len;

int log_open(const char *file, const char *root_path, int also_stderr)
{
    log_fp = fopen(file, "a");
    if (!log_fp)
        return -1;
    setvbuf(log_fp, NULL, _IOLBF, 0); /* survive a crash or kill -9 */
    log_stderr = also_stderr;
    snprintf(root, sizeof root, "%s", root_path);
    root_len = strlen(root);
    if (root_len == 1) /* root is "/" itself: keep paths as-is */
        root_len = 0;
    return 0;
}

void log_msg(const char *fmt, ...)
{
    char line[1024];
    va_list ap;
    va_start(ap, fmt);
    vsnprintf(line, sizeof line, fmt, ap);
    va_end(ap);

    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    struct tm tm;
    localtime_r(&ts.tv_sec, &tm);
    char stamp[32];
    strftime(stamp, sizeof stamp, "%H:%M:%S", &tm);
    if (log_fp)
        fprintf(log_fp, "%s.%06ld %s\n", stamp, ts.tv_nsec / 1000, line);
    if (log_stderr)
        fprintf(stderr, "%s\n", line);
}

/* Where does this node live right now? The O_PATH fd follows renames, and
 * /proc/self/fd/N shows the inode's current path, so the log stays correct
 * after files move. The path is shown relative to the mount (root = "/"). */
const char *log_node_path(const struct node *n, char *buf, size_t len)
{
    char proc[64], full[PATH_MAX];
    if (!n) {
        snprintf(buf, len, "?");
        return buf;
    }
    snprintf(proc, sizeof proc, "/proc/self/fd/%d", n->fd);
    ssize_t r = readlink(proc, full, sizeof full - 1);
    if (r < 0) {
        snprintf(buf, len, "<node %llu>", (unsigned long long)n->nodeid);
        return buf;
    }
    full[r] = '\0';
    const char *p = full;
    if (strncmp(full, root, root_len) == 0 && (full[root_len] == '/' || full[root_len] == '\0'))
        p = full + root_len;
    snprintf(buf, len, "%s", *p ? p : "/");
    return buf;
}

void log_close(void)
{
    if (log_fp)
        fclose(log_fp);
    log_fp = NULL;
}
