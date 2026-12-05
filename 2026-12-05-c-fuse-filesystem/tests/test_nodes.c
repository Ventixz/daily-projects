/* test_nodes.c - unit tests for the node table (no mount, no root needed). */
#include "../src/bbfs.h"

#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <unistd.h>

static int failures, checks;
#define CHECK(cond)                                                          \
    do {                                                                     \
        checks++;                                                            \
        if (!(cond)) {                                                       \
            failures++;                                                      \
            fprintf(stderr, "%s:%d: CHECK failed: %s\n", __FILE__, __LINE__, #cond); \
        }                                                                    \
    } while (0)

static int fd_open(int fd)
{
    return fcntl(fd, F_GETFD) != -1 || errno != EBADF;
}

static void test_root(void)
{
    struct node_table t;
    CHECK(nodes_init(&t, -1, 1, 2) == 0);
    struct node *root = nodes_get(&t, FUSE_ROOT_ID);
    CHECK(root && root->dev == 1 && root->ino == 2);
    CHECK(nodes_find(&t, 1, 2) == root);
    nodes_forget(&t, FUSE_ROOT_ID, 1000); /* the root is never forgotten */
    CHECK(nodes_get(&t, FUSE_ROOT_ID) == root);
    nodes_destroy(&t);
}

static void test_lookup_counts_and_fd_close(void)
{
    struct node_table t;
    CHECK(nodes_init(&t, -1, 1, 2) == 0);
    int fd = open("/dev/null", O_RDONLY);
    struct node *n = nodes_insert(&t, 1, 42, fd);
    CHECK(n && n->nodeid != FUSE_ROOT_ID && n->nlookup == 0);
    uint64_t id = n->nodeid;
    n->nlookup = 3; /* three LOOKUP replies */
    nodes_forget(&t, id, 2);
    CHECK(nodes_get(&t, id) == n && n->nlookup == 1);
    CHECK(fd_open(fd));
    nodes_forget(&t, id, 1);
    CHECK(nodes_get(&t, id) == NULL);
    CHECK(nodes_find(&t, 1, 42) == NULL);
    CHECK(!fd_open(fd)); /* the node's fd is closed when the node goes */
    nodes_forget(&t, id, 1);  /* forgetting an unknown id is harmless */
    nodes_forget(&t, 999, 1);
    CHECK(t.count == 1);
    nodes_destroy(&t);
}

static void test_ids_never_reused(void)
{
    struct node_table t;
    CHECK(nodes_init(&t, -1, 1, 2) == 0);
    struct node *a = nodes_insert(&t, 1, 10, -1);
    uint64_t first = a->nodeid;
    a->nlookup = 1;
    nodes_forget(&t, first, 1);
    struct node *b = nodes_insert(&t, 1, 10, -1); /* same inode, new life */
    CHECK(b->nodeid != first);
    nodes_destroy(&t);
}

static void test_same_ino_different_dev(void)
{
    struct node_table t;
    CHECK(nodes_init(&t, -1, 1, 2) == 0);
    struct node *a = nodes_insert(&t, 5, 100, -1);
    struct node *b = nodes_insert(&t, 6, 100, -1);
    CHECK(a != b && nodes_find(&t, 5, 100) == a && nodes_find(&t, 6, 100) == b);
    nodes_destroy(&t);
}

static void test_growth_and_removal(void)
{
    enum { N = 20000 };
    struct node_table t;
    CHECK(nodes_init(&t, -1, 1, 2) == 0);
    static uint64_t ids[N];
    for (int i = 0; i < N; i++) {
        struct node *n = nodes_insert(&t, 7, (ino_t)(1000 + i), -1);
        n->nlookup = 1;
        ids[i] = n->nodeid;
    }
    CHECK(t.count == N + 1);
    CHECK(t.nbuckets >= N / 2);
    int ok = 1;
    for (int i = 0; i < N; i++) {
        struct node *n = nodes_get(&t, ids[i]);
        ok &= n && n->ino == (ino_t)(1000 + i) && nodes_find(&t, 7, n->ino) == n;
    }
    CHECK(ok);
    for (int i = 0; i < N; i += 2) /* drop every other node */
        nodes_forget(&t, ids[i], 1);
    CHECK(t.count == N / 2 + 1);
    ok = 1;
    for (int i = 0; i < N; i++)
        ok &= (nodes_get(&t, ids[i]) != NULL) == (i % 2 == 1);
    CHECK(ok);
    nodes_destroy(&t);
}

int main(void)
{
    test_root();
    test_lookup_counts_and_fd_close();
    test_ids_never_reused();
    test_same_ino_different_dev();
    test_growth_and_removal();
    printf("test_nodes: %d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
