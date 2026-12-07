/* Thread-safe call log for bbfs.
 *
 * Each call is written as one line with one write(2) on an O_APPEND file
 * descriptor, so lines from different FUSE worker threads never interleave.
 * Paths and names go through q(), which quotes them and escapes every byte
 * that is not printable ASCII, so a file called "x\nfake line" cannot forge
 * a log entry.
 */
#ifndef BBFS_LOG_H
#define BBFS_LOG_H

#include <stddef.h>

/* The caller's pid/uid for the current request, or NULL when no FUSE session
 * is running. fuse_get_context() must not be called before fuse_new(): its
 * pthread key isn't created yet, so pthread_getspecific() on the zero key can
 * return another library's data (ASan's, in the unit tests). bb_init() sets
 * log_in_session once the session exists. */
extern int log_in_session;
struct fuse_context *log_context(void);

/* Opens (creating if needed) the log file. Returns 0 or -errno. */
int log_open(const char *path);

/* Uses an already-open descriptor (tests use this with a pipe or file). */
void log_set_fd(int fd);

void log_close(void);

/* Writes "<time> [pid P uid U] <call> = <result>\n".
 * ret >= 0 is printed as a number, ret < 0 as an errno name (-ENOENT).
 * The call text is built from fmt like printf. */
void log_call(long long ret, const char *fmt, ...)
    __attribute__((format(printf, 2, 3)));

/* Writes "<time> <message>\n" for events that are not calls. */
void log_note(const char *fmt, ...) __attribute__((format(printf, 1, 2)));

/* Quotes and escapes s into a thread-local buffer. Up to Q_SLOTS results
 * can be live at once in one log_call. NULL prints as NULL. */
#define Q_SLOTS 4
const char *q(const char *s);

/* Same escaping for a byte buffer of known length (xattr values). */
const char *qn(const char *s, size_t n);

/* Escapes into a caller-supplied buffer. Returns the length written.
 * Exposed for the unit tests. */
size_t log_escape(char *out, size_t outsz, const char *s, size_t n);

#endif
