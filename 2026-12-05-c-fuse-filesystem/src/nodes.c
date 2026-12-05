/* nodes.c - nodeid <-> backing inode table with kernel lookup counts. */
#include "bbfs.h"

#include <stdlib.h>
#include <unistd.h>

#define INITIAL_BUCKETS 256

static size_t hash_id(uint64_t id, size_t nb)
{
    id ^= id >> 33;
    id *= 0xff51afd7ed558ccdULL;
    id ^= id >> 33;
    return (size_t)id & (nb - 1);
}

static size_t hash_key(dev_t dev, ino_t ino, size_t nb)
{
    return hash_id((uint64_t)ino * 31 + (uint64_t)dev, nb);
}

static int grow(struct node_table *t)
{
    size_t nb = t->nbuckets * 2;
    struct node **by_id = calloc(nb, sizeof *by_id);
    struct node **by_key = calloc(nb, sizeof *by_key);
    if (!by_id || !by_key) {
        free(by_id);
        free(by_key);
        return -1;
    }
    /* Every node is on exactly one by_id chain, so walking those visits all. */
    for (size_t i = 0; i < t->nbuckets; i++) {
        struct node *n = t->by_id[i];
        while (n) {
            struct node *next = n->next_id;
            size_t a = hash_id(n->nodeid, nb), b = hash_key(n->dev, n->ino, nb);
            n->next_id = by_id[a];
            by_id[a] = n;
            n->next_key = by_key[b];
            by_key[b] = n;
            n = next;
        }
    }
    free(t->by_id);
    free(t->by_key);
    t->by_id = by_id;
    t->by_key = by_key;
    t->nbuckets = nb;
    return 0;
}

static struct node *link_new(struct node_table *t, uint64_t id, dev_t dev, ino_t ino, int fd)
{
    if (t->count + 1 > t->nbuckets * 2 && grow(t) < 0)
        return NULL;
    struct node *n = calloc(1, sizeof *n);
    if (!n)
        return NULL;
    n->nodeid = id;
    n->dev = dev;
    n->ino = ino;
    n->fd = fd;
    size_t a = hash_id(id, t->nbuckets), b = hash_key(dev, ino, t->nbuckets);
    n->next_id = t->by_id[a];
    t->by_id[a] = n;
    n->next_key = t->by_key[b];
    t->by_key[b] = n;
    t->count++;
    return n;
}

int nodes_init(struct node_table *t, int root_fd, dev_t dev, ino_t ino)
{
    t->nbuckets = INITIAL_BUCKETS;
    t->count = 0;
    t->next_id = FUSE_ROOT_ID + 1;
    t->by_id = calloc(t->nbuckets, sizeof *t->by_id);
    t->by_key = calloc(t->nbuckets, sizeof *t->by_key);
    if (!t->by_id || !t->by_key)
        return -1;
    struct node *root = link_new(t, FUSE_ROOT_ID, dev, ino, root_fd);
    if (!root)
        return -1;
    root->nlookup = 1; /* the kernel holds the root implicitly; never freed */
    return 0;
}

struct node *nodes_get(struct node_table *t, uint64_t nodeid)
{
    for (struct node *n = t->by_id[hash_id(nodeid, t->nbuckets)]; n; n = n->next_id)
        if (n->nodeid == nodeid)
            return n;
    return NULL;
}

struct node *nodes_find(struct node_table *t, dev_t dev, ino_t ino)
{
    for (struct node *n = t->by_key[hash_key(dev, ino, t->nbuckets)]; n; n = n->next_key)
        if (n->dev == dev && n->ino == ino)
            return n;
    return NULL;
}

struct node *nodes_insert(struct node_table *t, dev_t dev, ino_t ino, int fd)
{
    return link_new(t, t->next_id++, dev, ino, fd);
}

static void unlink_node(struct node_table *t, struct node *victim)
{
    struct node **pp = &t->by_id[hash_id(victim->nodeid, t->nbuckets)];
    while (*pp != victim)
        pp = &(*pp)->next_id;
    *pp = victim->next_id;
    pp = &t->by_key[hash_key(victim->dev, victim->ino, t->nbuckets)];
    while (*pp != victim)
        pp = &(*pp)->next_key;
    *pp = victim->next_key;
    t->count--;
}

void nodes_forget(struct node_table *t, uint64_t nodeid, uint64_t n)
{
    if (nodeid == FUSE_ROOT_ID)
        return;
    struct node *node = nodes_get(t, nodeid);
    if (!node)
        return;
    node->nlookup = n >= node->nlookup ? 0 : node->nlookup - n;
    if (node->nlookup)
        return;
    unlink_node(t, node);
    if (node->fd >= 0)
        close(node->fd);
    free(node);
}

void nodes_destroy(struct node_table *t)
{
    for (size_t i = 0; t->by_id && i < t->nbuckets; i++) {
        struct node *n = t->by_id[i];
        while (n) {
            struct node *next = n->next_id;
            if (n->fd >= 0)
                close(n->fd);
            free(n);
            n = next;
        }
    }
    free(t->by_id);
    free(t->by_key);
    t->by_id = t->by_key = NULL;
    t->count = 0;
}
