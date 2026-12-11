/* bbfs.h - the request handler: one FUSE request in, at most one reply out.
 *
 * bbfs_handle() never touches /dev/fuse itself. Replies go through the send()
 * callback, so the tests can feed hand-made requests and inspect the replies
 * without mounting anything.
 */
#ifndef BBFS_H
#define BBFS_H

#include <stdint.h>
#include <stdio.h>
#include <sys/types.h>
#include <sys/uio.h>

#include "nodes.h"

#define BBFS_MAX_WRITE (128 * 1024)
/* A read from /dev/fuse must have room for the largest WRITE request. */
#define BBFS_BUFSIZE (BBFS_MAX_WRITE + 4096)

struct handle;

struct bbfs {
    struct node_table nodes;
    char *root;               /* realpath of the mirrored directory */
    FILE *log;                /* NULL = no logging */
    double timeout;           /* how long the kernel may cache entries and attributes */
    int chown_new;            /* running as root: give new files to the caller */

    uint32_t proto_minor;     /* negotiated in INIT */
    int initialized;
    int destroyed;

    struct handle *handles;   /* open files/dirs; fh = index + 1 */
    size_t nhandles;

    /* Reply sink. Returns bytes written or -1 with errno set. */
    ssize_t (*send)(struct bbfs *fs, const struct iovec *iov, int iovcnt);
    int devfd;

    char line[2048];          /* the log line being built for this request */
    size_t linelen;
};

/* Opens root and sets up the node table. Returns 0 or -1 with errno set. */
int bbfs_init(struct bbfs *fs, const char *root);
void bbfs_destroy(struct bbfs *fs);

/* Handle one request exactly as read from /dev/fuse. */
void bbfs_handle(struct bbfs *fs, const void *buf, size_t len);

/* Default send(): writev to fs->devfd. */
ssize_t bbfs_send_dev(struct bbfs *fs, const struct iovec *iov, int iovcnt);

const char *bbfs_opname(uint32_t opcode);

/* Pack one directory entry in the FUSE wire format. Returns the bytes it
 * takes (8-byte aligned), or 0 if it does not fit in `room`. */
size_t bbfs_add_dirent(char *buf, size_t room, uint64_t ino, uint64_t off,
                       uint32_t type, const char *name, size_t namelen);

#endif
