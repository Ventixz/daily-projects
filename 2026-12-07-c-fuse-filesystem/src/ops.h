/* bbfs filesystem operations.
 *
 * Every operation maps a FUSE path ("/a/b/c") onto the backing directory
 * held open as bb_state.rootfd, does the real syscall there, logs the call
 * and its result, and returns 0/-errno (or a byte count) to the kernel.
 */
#ifndef BBFS_OPS_H
#define BBFS_OPS_H

#define FUSE_USE_VERSION 31
#include <fuse.h>
#include <sys/types.h>

struct bb_state {
    int rootfd;        /* O_PATH descriptor of the backing directory */
    uid_t euid;        /* the daemon's own euid; root hands files to the caller */
};

extern struct bb_state bb_state;
extern const struct fuse_operations bb_ops;

/* A parent directory descriptor plus the final path component.
 * Exposed so the unit tests can check that it stays inside the root. */
struct bb_loc {
    int dfd;
    int owned;         /* 1 if dfd must be closed */
    char name[256];
};

int bb_loc_get(const char *path, struct bb_loc *loc);
void bb_loc_put(struct bb_loc *loc);

#endif
