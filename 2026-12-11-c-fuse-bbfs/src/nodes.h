/* nodes.h - the table that maps FUSE node ids to real files.
 *
 * The kernel never sends us paths. It sends a 64-bit "node id" that we handed
 * out in an earlier LOOKUP/CREATE/MKDIR reply. Each node here holds an O_PATH
 * file descriptor on the real file under the mirrored root, so every operation
 * is relative to an open handle instead of a path string. That keeps the node
 * valid across renames done by anyone, through the mount or behind its back.
 */
#ifndef BBFS_NODES_H
#define BBFS_NODES_H

#include <stdint.h>
#include <sys/types.h>

struct node {
    uint64_t nodeid;     /* what the kernel calls it; never reused */
    dev_t dev;           /* identity of the real inode, used to give  */
    ino_t ino;           /* hard links the same node id               */
    int fd;              /* O_PATH | O_NOFOLLOW on the real file      */
    mode_t type;         /* S_IFREG, S_IFDIR, S_IFLNK... (never changes) */
    uint64_t nlookup;    /* how many references the kernel holds      */
    struct node *next_id;  /* hash chain keyed by nodeid  */
    struct node *next_ino; /* hash chain keyed by dev/ino */
};

struct node_table {
    struct node **by_id;
    struct node **by_ino;
    size_t nbuckets;
    size_t count;
    uint64_t next_id;
};

/* Takes ownership of root_fd. The root is node id 1 (FUSE_ROOT_ID) and is never forgotten. */
int nodes_init(struct node_table *t, int root_fd, dev_t dev, ino_t ino);
void nodes_destroy(struct node_table *t);

struct node *nodes_get(struct node_table *t, uint64_t nodeid);

/* Find the node for (dev, ino), or create one that takes ownership of *fd.
 * Either way nlookup goes up by one. If an existing node was found, *fd is
 * closed and set to -1 (the old handle already points at the same inode).
 * Returns NULL only when out of memory, in which case *fd is left open. */
struct node *nodes_ref(struct node_table *t, int *fd, dev_t dev, ino_t ino);

/* Drop n references (a FORGET). Frees the node and closes its fd at zero.
 * Returns 1 if the node was freed. Unknown ids and the root are ignored. */
int nodes_forget(struct node_table *t, uint64_t nodeid, uint64_t n);

#endif
