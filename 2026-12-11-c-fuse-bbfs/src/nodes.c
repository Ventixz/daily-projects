/* nodes.c - two hash indexes over the same set of nodes. */
#include "nodes.h"

#include <stdlib.h>
#include <unistd.h>

#define ROOT_ID 1

static size_t hash_id(uint64_t id, size_t nb) {
    id ^= id >> 33;
    id *= 0xff51afd7ed558ccdULL;
    id ^= id >> 33;
    return (size_t)(id & (nb - 1));
}

static size_t hash_ino(dev_t dev, ino_t ino, size_t nb) {
    return hash_id((uint64_t)ino * 31 + (uint64_t)dev, nb);
}

static void link_node(struct node_table *t, struct node *n) {
    size_t a = hash_id(n->nodeid, t->nbuckets);
    size_t b = hash_ino(n->dev, n->ino, t->nbuckets);
    n->next_id = t->by_id[a];
    t->by_id[a] = n;
    n->next_ino = t->by_ino[b];
    t->by_ino[b] = n;
}

static int grow(struct node_table *t) {
    size_t nb = t->nbuckets * 2;
    struct node **a = calloc(nb, sizeof *a);
    struct node **b = calloc(nb, sizeof *b);
    if (!a || !b) {
        free(a);
        free(b);
        return -1;
    }
    struct node **old = t->by_id;
    size_t oldnb = t->nbuckets;
    free(t->by_ino);
    t->by_id = a;
    t->by_ino = b;
    t->nbuckets = nb;
    for (size_t i = 0; i < oldnb; i++) {
        struct node *n = old[i];
        while (n) {
            struct node *next = n->next_id;
            link_node(t, n);
            n = next;
        }
    }
    free(old);
    return 0;
}

int nodes_init(struct node_table *t, int root_fd, dev_t dev, ino_t ino) {
    t->nbuckets = 64;
    t->count = 0;
    t->next_id = ROOT_ID + 1;
    t->by_id = calloc(t->nbuckets, sizeof *t->by_id);
    t->by_ino = calloc(t->nbuckets, sizeof *t->by_ino);
    struct node *root = calloc(1, sizeof *root);
    if (!t->by_id || !t->by_ino || !root) {
        free(t->by_id);
        free(t->by_ino);
        free(root);
        return -1;
    }
    root->nodeid = ROOT_ID;
    root->dev = dev;
    root->ino = ino;
    root->fd = root_fd;
    root->nlookup = 1;
    link_node(t, root);
    t->count = 1;
    return 0;
}

void nodes_destroy(struct node_table *t) {
    for (size_t i = 0; i < t->nbuckets; i++) {
        struct node *n = t->by_id[i];
        while (n) {
            struct node *next = n->next_id;
            close(n->fd);
            free(n);
            n = next;
        }
    }
    free(t->by_id);
    free(t->by_ino);
    t->by_id = t->by_ino = NULL;
    t->count = 0;
}

struct node *nodes_get(struct node_table *t, uint64_t nodeid) {
    for (struct node *n = t->by_id[hash_id(nodeid, t->nbuckets)]; n; n = n->next_id)
        if (n->nodeid == nodeid)
            return n;
    return NULL;
}

struct node *nodes_ref(struct node_table *t, int *fd, dev_t dev, ino_t ino) {
    for (struct node *n = t->by_ino[hash_ino(dev, ino, t->nbuckets)]; n; n = n->next_ino) {
        if (n->dev == dev && n->ino == ino) {
            n->nlookup++;
            close(*fd);
            *fd = -1;
            return n;
        }
    }
    if (t->count * 2 >= t->nbuckets && grow(t) < 0)
        return NULL;
    struct node *n = calloc(1, sizeof *n);
    if (!n)
        return NULL;
    n->nodeid = t->next_id++;
    n->dev = dev;
    n->ino = ino;
    n->fd = *fd;
    n->nlookup = 1;
    *fd = -1;
    link_node(t, n);
    t->count++;
    return n;
}

static void unlink_chain(struct node **head, struct node *n, int by_id) {
    while (*head) {
        if (*head == n) {
            *head = by_id ? n->next_id : n->next_ino;
            return;
        }
        head = by_id ? &(*head)->next_id : &(*head)->next_ino;
    }
}

int nodes_forget(struct node_table *t, uint64_t nodeid, uint64_t count) {
    if (nodeid == ROOT_ID)
        return 0;
    struct node *n = nodes_get(t, nodeid);
    if (!n)
        return 0;
    n->nlookup = count >= n->nlookup ? 0 : n->nlookup - count;
    if (n->nlookup > 0)
        return 0;
    unlink_chain(&t->by_id[hash_id(n->nodeid, t->nbuckets)], n, 1);
    unlink_chain(&t->by_ino[hash_ino(n->dev, n->ino, t->nbuckets)], n, 0);
    close(n->fd);
    free(n);
    t->count--;
    return 1;
}
