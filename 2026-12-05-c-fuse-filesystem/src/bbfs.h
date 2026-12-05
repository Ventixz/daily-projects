/* bbfs.h - shared declarations for the Big Brother File System.
 *
 * bbfs mirrors one directory (the "root") at a mountpoint and logs every
 * request the kernel sends it. It talks to the kernel's FUSE driver directly
 * through /dev/fuse, using the wire structs from <linux/fuse.h>; there is no
 * libfuse underneath. */
#ifndef BBFS_H
#define BBFS_H

#define _GNU_SOURCE
#include <linux/fuse.h>
#include <limits.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <sys/types.h>

/* ---- node table (nodes.c) ---------------------------------------------
 * The kernel names files by a 64-bit "nodeid" that we hand out in LOOKUP
 * replies. Each node pins its backing inode with an O_PATH file descriptor,
 * so a node stays valid across renames (and even unlinks) in the backing
 * tree. Nodes are also indexed by (st_dev, st_ino) so that two names for the
 * same inode (hard links) share one nodeid, as they would on a real fs. */
struct node {
    uint64_t nodeid;
    dev_t dev;
    ino_t ino;
    int fd;                 /* O_PATH fd on the backing inode, or -1 */
    uint64_t nlookup;       /* kernel references; freed when it hits 0 */
    struct node *next_id;   /* hash chain keyed by nodeid */
    struct node *next_key;  /* hash chain keyed by (dev, ino) */
};

struct node_table {
    struct node **by_id;
    struct node **by_key;
    size_t nbuckets;        /* always a power of two */
    size_t count;
    uint64_t next_id;
};

int  nodes_init(struct node_table *t, int root_fd, dev_t dev, ino_t ino);
struct node *nodes_get(struct node_table *t, uint64_t nodeid);
struct node *nodes_find(struct node_table *t, dev_t dev, ino_t ino);
struct node *nodes_insert(struct node_table *t, dev_t dev, ino_t ino, int fd);
void nodes_forget(struct node_table *t, uint64_t nodeid, uint64_t n);
void nodes_destroy(struct node_table *t);

/* ---- log (log.c) -------------------------------------------------------- */
int  log_open(const char *file, const char *root_path, int also_stderr);
void log_msg(const char *fmt, ...) __attribute__((format(printf, 1, 2)));
const char *log_node_path(const struct node *n, char *buf, size_t len);
void log_close(void);

/* ---- filesystem (ops.c) ------------------------------------------------ */
#define BBFS_MAX_WRITE (128 * 1024)
#define BBFS_BUFSIZE   (BBFS_MAX_WRITE + 4096)

struct fs {
    int devfd;                  /* /dev/fuse */
    struct node_table nodes;
    double timeout;             /* entry/attr cache timeout, seconds */
    uint32_t proto_minor;       /* negotiated in INIT */
    int initialized;
    int destroyed;
    unsigned char *in;          /* request buffer, BBFS_BUFSIZE */
    unsigned char *out;         /* reply payload buffer, BBFS_BUFSIZE */
};

/* Handle one request of n bytes sitting in fs->in. */
void fs_dispatch(struct fs *fs, size_t n);
const char *fs_opname(uint32_t opcode);

#endif
