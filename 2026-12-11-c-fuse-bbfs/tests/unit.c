/* unit.c - tests that need no mount: the node table, dirent packing, and the
 * request handler driven with hand-built requests and a fake reply sink. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <stddef.h>
#include <fcntl.h>
#include <linux/fuse.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

#include "bbfs.h"
#include "nodes.h"

static int failures, checks;
static const char *current;

#define CHECK(cond)                                                                \
    do {                                                                           \
        checks++;                                                                  \
        if (!(cond)) {                                                             \
            failures++;                                                            \
            fprintf(stderr, "FAIL %s: %s:%d: %s\n", current, __FILE__, __LINE__, #cond); \
        }                                                                          \
    } while (0)

/* ------------------------------------------------------------ fake kernel */

static unsigned char last[BBFS_BUFSIZE];
static size_t last_len;
static int replies;
static int fail_next_send; /* pretend the kernel dropped the reply */

static ssize_t capture(struct bbfs *fs, const struct iovec *iov, int n) {
    (void)fs;
    replies++;
    if (fail_next_send) {
        fail_next_send = 0;
        errno = ENOENT;
        return -1;
    }
    last_len = 0;
    for (int i = 0; i < n; i++) {
        memcpy(last + last_len, iov[i].iov_base, iov[i].iov_len);
        last_len += iov[i].iov_len;
    }
    return (ssize_t)last_len;
}

static const struct fuse_out_header *out_hdr(void) { return (const void *)last; }
static const void *out_body(void) { return last + sizeof(struct fuse_out_header); }

static uint64_t next_unique = 1;

/* Build and send one request: header + up to three body pieces. Returns the
 * reply's error (0 or -errno), or 1 if there was no reply. */
static int call(struct bbfs *fs, uint32_t op, uint64_t node, const void *a, size_t alen,
                const void *b, size_t blen, const void *c, size_t clen) {
    static unsigned char buf[BBFS_BUFSIZE];
    struct fuse_in_header h = {.opcode = op, .unique = next_unique++, .nodeid = node, .pid = 42};
    size_t len = sizeof h;
    if (alen)
        memcpy(buf + len, a, alen), len += alen;
    if (blen)
        memcpy(buf + len, b, blen), len += blen;
    if (clen)
        memcpy(buf + len, c, clen), len += clen;
    h.len = (uint32_t)len;
    memcpy(buf, &h, sizeof h);
    int before = replies;
    bbfs_handle(fs, buf, len);
    if (replies == before)
        return 1;
    if (!fail_next_send && last_len >= sizeof(struct fuse_out_header))
        if (out_hdr()->unique != h.unique || out_hdr()->len != last_len)
            return 999; /* malformed reply */
    return out_hdr()->error;
}

#define CALL0(fs, op, node) call(fs, op, node, NULL, 0, NULL, 0, NULL, 0)
#define CALL1(fs, op, node, a, al) call(fs, op, node, a, al, NULL, 0, NULL, 0)
#define CALL2(fs, op, node, a, al, b, bl) call(fs, op, node, a, al, b, bl, NULL, 0)

static char tmproot[] = "/tmp/bbfs-unit-XXXXXX";

static void write_file(const char *rel, const char *content) {
    char p[512];
    snprintf(p, sizeof p, "%s/%s", tmproot, rel);
    FILE *f = fopen(p, "w");
    fputs(content, f);
    fclose(f);
}

static void setup(struct bbfs *fs, FILE *log) {
    if (bbfs_init(fs, tmproot) < 0) {
        perror("bbfs_init");
        exit(1);
    }
    fs->send = capture;
    fs->log = log;
    struct fuse_init_in in = {.major = 7, .minor = 39, .max_readahead = 65536,
                              .flags = FUSE_ASYNC_READ | FUSE_BIG_WRITES | FUSE_POSIX_LOCKS};
    int e = CALL1(fs, FUSE_INIT, 0, &in, sizeof in);
    if (e != 0) {
        fprintf(stderr, "INIT failed: %d\n", e);
        exit(1);
    }
}

static uint64_t lookup(struct bbfs *fs, uint64_t parent, const char *name) {
    if (CALL1(fs, FUSE_LOOKUP, parent, name, strlen(name) + 1) != 0)
        return 0;
    return ((const struct fuse_entry_out *)out_body())->nodeid;
}

/* ------------------------------------------------------------ tests */

static void test_node_table(void) {
    current = "node table";
    struct node_table t;
    int rootfd = open("/", O_PATH);
    CHECK(nodes_init(&t, rootfd, 1, 2) == 0);
    CHECK(nodes_get(&t, 1) && nodes_get(&t, 1)->fd == rootfd);

    int fd = open("/", O_PATH);
    struct node *a = nodes_ref(&t, &fd, 9, 100);
    CHECK(a && a->nodeid == 2 && a->nlookup == 1 && fd == -1);

    /* Same inode again (a hard link, or a second lookup): same node, the new fd is closed. */
    fd = open("/", O_PATH);
    int kept = fd;
    struct node *b = nodes_ref(&t, &fd, 9, 100);
    CHECK(b == a && a->nlookup == 2 && fd == -1);
    CHECK(fcntl(kept, F_GETFD) == -1 && errno == EBADF);

    CHECK(nodes_forget(&t, 2, 1) == 0 && a->nlookup == 1);
    CHECK(nodes_forget(&t, 2, 5) == 1);  /* over-forgetting just frees it */
    CHECK(nodes_get(&t, 2) == NULL);
    CHECK(nodes_forget(&t, 2, 1) == 0);  /* unknown id: ignored */
    CHECK(nodes_forget(&t, 1, 100) == 0 && nodes_get(&t, 1)); /* root stays */

    /* Ids are never reused, even after a node is freed. */
    fd = open("/", O_PATH);
    struct node *c = nodes_ref(&t, &fd, 9, 100);
    CHECK(c && c->nodeid == 3);

    /* Many nodes force the table to grow; every one must still be findable both ways. */
    enum { N = 5000 };
    uint64_t ids[N];
    for (int i = 0; i < N; i++) {
        fd = open("/", O_PATH);
        struct node *n = nodes_ref(&t, &fd, 7, (ino_t)(1000 + i));
        ids[i] = n ? n->nodeid : 0;
    }
    int ok = 1;
    for (int i = 0; i < N; i++) {
        struct node *n = nodes_get(&t, ids[i]);
        if (!n || n->ino != (ino_t)(1000 + i))
            ok = 0;
        fd = open("/", O_PATH);
        if (nodes_ref(&t, &fd, 7, (ino_t)(1000 + i)) != n)
            ok = 0;
    }
    CHECK(ok);
    CHECK(t.count == N + 2);
    for (int i = 0; i < N; i++)
        nodes_forget(&t, ids[i], 2);
    CHECK(t.count == 2);
    nodes_destroy(&t);
}

static void test_dirent_packing(void) {
    current = "dirent packing";
    char buf[64];
    memset(buf, 0xAA, sizeof buf);
    size_t n = bbfs_add_dirent(buf, sizeof buf, 7, 99, DT_REG, "abc", 3);
    CHECK(n == 32);                        /* 24-byte header + 3, rounded up to 8 */
    struct fuse_dirent d;
    memcpy(&d, buf, sizeof d);
    CHECK(d.ino == 7 && d.off == 99 && d.namelen == 3 && d.type == DT_REG);
    CHECK(memcmp(buf + 24, "abc\0\0\0\0\0", 8) == 0); /* padding is zeroed */
    CHECK(bbfs_add_dirent(buf, 31, 7, 99, DT_REG, "abc", 3) == 0); /* doesn't fit: nothing written */
    CHECK(bbfs_add_dirent(buf, 32, 7, 99, DT_REG, "12345678", 8) == 32); /* exact fit */
}

static void test_init(void) {
    current = "INIT negotiation";
    struct bbfs fs;
    CHECK(bbfs_init(&fs, tmproot) == 0);
    fs.send = capture;

    /* Anything before INIT is an error. */
    CHECK(CALL0(&fs, FUSE_GETATTR, 1) == -EIO);

    /* A newer major: answer with just our major so the kernel can retry. */
    struct fuse_init_in in = {.major = 8, .minor = 0};
    CHECK(CALL1(&fs, FUSE_INIT, 0, &in, sizeof in) == 0);
    CHECK(last_len == sizeof(struct fuse_out_header) + FUSE_COMPAT_INIT_OUT_SIZE);
    CHECK(((const struct fuse_init_out *)out_body())->major == 7);
    CHECK(!fs.initialized);

    in = (struct fuse_init_in){.major = 7, .minor = 8};
    CHECK(CALL1(&fs, FUSE_INIT, 0, &in, sizeof in) == -EPROTO);

    /* An older kernel sends a 16-byte INIT. We take the lower minor and only
     * the flags it offered. */
    struct { uint32_t major, minor, ra, flags; } old = {7, 31, 4096, FUSE_ASYNC_READ | FUSE_POSIX_LOCKS};
    CHECK(CALL1(&fs, FUSE_INIT, 0, &old, sizeof old) == 0);
    const struct fuse_init_out *o = out_body();
    CHECK(o->major == 7 && o->minor == 31);
    CHECK(o->flags == FUSE_ASYNC_READ);    /* no locks: we never asked */
    CHECK(o->max_write == BBFS_MAX_WRITE);
    CHECK(fs.initialized && fs.proto_minor == 31);

    /* A newer minor than our header: we answer with ours. */
    in = (struct fuse_init_in){.major = 7, .minor = 99};
    CHECK(CALL1(&fs, FUSE_INIT, 0, &in, sizeof in) == 0);
    CHECK(((const struct fuse_init_out *)out_body())->minor == FUSE_KERNEL_MINOR_VERSION);
    bbfs_destroy(&fs);
}

static void test_malformed(void) {
    current = "malformed requests";
    struct bbfs fs;
    setup(&fs, NULL);

    /* A name with no NUL inside the request. */
    CHECK(CALL1(&fs, FUSE_LOOKUP, 1, "abc", 3) == -EINVAL);
    /* Names that would leave the directory. */
    CHECK(CALL1(&fs, FUSE_LOOKUP, 1, "..", 3) == -EINVAL);
    CHECK(CALL1(&fs, FUSE_LOOKUP, 1, ".", 2) == -EINVAL);
    CHECK(CALL1(&fs, FUSE_LOOKUP, 1, "a/b", 4) == -EINVAL);
    CHECK(CALL1(&fs, FUSE_LOOKUP, 1, "", 1) == -EINVAL);
    /* A node id we never gave out. */
    CHECK(CALL1(&fs, FUSE_LOOKUP, 12345, "x", 2) == -ESTALE);
    /* A truncated body. */
    CHECK(CALL1(&fs, FUSE_MKDIR, 1, "ab", 3) == -EINVAL);
    /* WRITE claiming more data than the request holds. */
    struct fuse_write_in w = {.fh = 1, .size = 100};
    CHECK(CALL2(&fs, FUSE_WRITE, 1, &w, sizeof w, "short", 5) == -EINVAL);
    /* File handles we never gave out. */
    struct fuse_read_in rd = {.fh = 77, .size = 10};
    CHECK(CALL1(&fs, FUSE_READ, 1, &rd, sizeof rd) == -EBADF);
    rd.fh = 0;
    CHECK(CALL1(&fs, FUSE_READ, 1, &rd, sizeof rd) == -EBADF);
    /* Unknown opcode. */
    CHECK(CALL0(&fs, 9999, 1) == -ENOSYS);
    CHECK(CALL0(&fs, FUSE_GETLK, 1) == -ENOSYS);
    /* No reply at all: FORGET, INTERRUPT, a header shorter than its claimed length. */
    struct fuse_forget_in f = {.nlookup = 1};
    CHECK(CALL1(&fs, FUSE_FORGET, 12345, &f, sizeof f) == 1);
    CHECK(CALL0(&fs, FUSE_INTERRUPT, 0) == 1);
    int before = replies;
    unsigned char junk[8] = {0};
    bbfs_handle(&fs, junk, sizeof junk);
    struct fuse_in_header lie = {.len = 500, .opcode = FUSE_GETATTR, .unique = 5, .nodeid = 1};
    bbfs_handle(&fs, &lie, sizeof lie);
    CHECK(replies == before);
    bbfs_destroy(&fs);
}

static void test_file_ops(void) {
    current = "file operations through the handler";
    struct bbfs fs;
    setup(&fs, NULL);
    write_file("hello.txt", "hello, world\n");

    uint64_t id = lookup(&fs, 1, "hello.txt");
    CHECK(id > 1);
    const struct fuse_entry_out *e = out_body();
    struct stat st;
    char p[512];
    snprintf(p, sizeof p, "%s/hello.txt", tmproot);
    stat(p, &st);
    CHECK(e->attr.ino == st.st_ino && e->attr.size == 13 && S_ISREG(e->attr.mode));
    CHECK(e->entry_valid == 1 && e->attr_valid == 1);

    CHECK(lookup(&fs, 1, "hello.txt") == id); /* same inode, same node */
    CHECK(nodes_get(&fs.nodes, id)->nlookup == 2);
    CHECK(CALL1(&fs, FUSE_LOOKUP, 1, "missing", 8) == -ENOENT);

    struct fuse_open_in oi = {.flags = O_RDWR};
    CHECK(CALL1(&fs, FUSE_OPEN, id, &oi, sizeof oi) == 0);
    uint64_t fh = ((const struct fuse_open_out *)out_body())->fh;
    CHECK(fh == 1);

    struct fuse_read_in rd = {.fh = fh, .offset = 7, .size = 100};
    CHECK(CALL1(&fs, FUSE_READ, id, &rd, sizeof rd) == 0);
    CHECK(last_len - sizeof(struct fuse_out_header) == 6 && memcmp(out_body(), "world\n", 6) == 0);

    struct fuse_write_in w = {.fh = fh, .offset = 0, .size = 5};
    CHECK(CALL2(&fs, FUSE_WRITE, id, &w, sizeof w, "HELLO", 5) == 0);
    CHECK(((const struct fuse_write_out *)out_body())->size == 5);
    FILE *f = fopen(p, "r");
    char got[64] = {0};
    CHECK(fread(got, 1, sizeof got - 1, f) == 13);
    fclose(f);
    CHECK(strcmp(got, "HELLO, world\n") == 0);

    /* GETATTR through the open handle, then SETATTR truncate + chmod. */
    struct fuse_getattr_in gi = {.getattr_flags = FUSE_GETATTR_FH, .fh = fh};
    CHECK(CALL1(&fs, FUSE_GETATTR, id, &gi, sizeof gi) == 0);
    CHECK(((const struct fuse_attr_out *)out_body())->attr.size == 13);
    struct fuse_setattr_in sa = {.valid = FATTR_SIZE | FATTR_MODE, .size = 5, .mode = S_IFREG | 0600};
    CHECK(CALL1(&fs, FUSE_SETATTR, id, &sa, sizeof sa) == 0);
    stat(p, &st);
    CHECK(st.st_size == 5 && (st.st_mode & 07777) == 0600);

    /* Explicit times. */
    sa = (struct fuse_setattr_in){.valid = FATTR_MTIME | FATTR_ATIME, .mtime = 1000000000, .atime = 1234567890};
    CHECK(CALL1(&fs, FUSE_SETATTR, id, &sa, sizeof sa) == 0);
    stat(p, &st);
    CHECK(st.st_mtime == 1000000000 && st.st_atime == 1234567890);

    struct fuse_release_in rel = {.fh = fh};
    CHECK(CALL1(&fs, FUSE_RELEASE, id, &rel, sizeof rel) == 0);
    CHECK(CALL1(&fs, FUSE_RELEASE, id, &rel, sizeof rel) == -EBADF); /* double release */

    /* CREATE gives an entry and an open handle in one reply. */
    struct fuse_create_in ci = {.flags = O_WRONLY | O_EXCL, .mode = S_IFREG | 0640};
    CHECK(CALL2(&fs, FUSE_CREATE, 1, &ci, sizeof ci, "new.txt", 8) == 0);
    CHECK(last_len == sizeof(struct fuse_out_header) + sizeof(struct fuse_entry_out) + sizeof(struct fuse_open_out));
    CHECK(CALL2(&fs, FUSE_CREATE, 1, &ci, sizeof ci, "new.txt", 8) == -EEXIST);

    /* MKDIR, RENAME into it, RMDIR refuses a non-empty dir. */
    struct fuse_mkdir_in mi = {.mode = 0755};
    CHECK(CALL2(&fs, FUSE_MKDIR, 1, &mi, sizeof mi, "sub", 4) == 0);
    uint64_t sub = ((const struct fuse_entry_out *)out_body())->nodeid;
    struct fuse_rename_in rn = {.newdir = sub};
    CHECK(call(&fs, FUSE_RENAME, 1, &rn, sizeof rn, "new.txt", 8, "moved.txt", 10) == 0);
    snprintf(p, sizeof p, "%s/sub/moved.txt", tmproot);
    CHECK(access(p, F_OK) == 0);
    CHECK(CALL1(&fs, FUSE_RMDIR, 1, "sub", 4) == -ENOTEMPTY);
    rn.newdir = 4242;
    CHECK(call(&fs, FUSE_RENAME, 1, &rn, sizeof rn, "hello.txt", 10, "x", 2) == -ESTALE);

    /* SYMLINK: name first, then the target, which may contain slashes. */
    CHECK(CALL2(&fs, FUSE_SYMLINK, 1, "ln", 3, "sub/moved.txt", 14) == 0);
    uint64_t ln = ((const struct fuse_entry_out *)out_body())->nodeid;
    CHECK(CALL0(&fs, FUSE_READLINK, ln) == 0);
    CHECK(last_len - sizeof(struct fuse_out_header) == 13 && memcmp(out_body(), "sub/moved.txt", 13) == 0);
    bbfs_destroy(&fs);
}

static void test_interrupted_entry(void) {
    current = "dropped entry reply undoes the reference";
    struct bbfs fs;
    setup(&fs, NULL);
    write_file("gone.txt", "x");
    uint64_t id = lookup(&fs, 1, "gone.txt");
    CHECK(nodes_get(&fs.nodes, id)->nlookup == 1);
    fail_next_send = 1;
    CALL1(&fs, FUSE_LOOKUP, 1, "gone.txt", 9);
    CHECK(nodes_get(&fs.nodes, id)->nlookup == 1); /* not 2 */
    /* And a brand-new node is freed outright. */
    write_file("fresh.txt", "y");
    size_t before = fs.nodes.count;
    fail_next_send = 1;
    CALL1(&fs, FUSE_LOOKUP, 1, "fresh.txt", 10);
    CHECK(fs.nodes.count == before);
    bbfs_destroy(&fs);
}

static void test_readdir_paging(void) {
    current = "READDIR across many small buffers";
    struct bbfs fs;
    setup(&fs, NULL);
    struct fuse_mkdir_in mi = {.mode = 0755};
    CHECK(CALL2(&fs, FUSE_MKDIR, 1, &mi, sizeof mi, "many", 5) == 0);
    uint64_t dir = ((const struct fuse_entry_out *)out_body())->nodeid;
    enum { N = 300 };
    for (int i = 0; i < N; i++) {
        char rel[64];
        snprintf(rel, sizeof rel, "many/file-with-a-longish-name-%03d", i);
        write_file(rel, "");
    }
    CHECK(CALL0(&fs, FUSE_OPENDIR, dir) == 0);
    uint64_t fh = ((const struct fuse_open_out *)out_body())->fh;

    static char seen[N];
    int dots = 0, total = 0, dup = 0, calls = 0;
    uint64_t off = 0;
    for (;;) {
        /* 100 bytes holds one or two entries, so most calls end on an entry
         * that doesn't fit and must be kept for the next call. */
        struct fuse_read_in rd = {.fh = fh, .offset = off, .size = 100};
        if (CALL1(&fs, FUSE_READDIR, dir, &rd, sizeof rd) != 0)
            break;
        size_t len = last_len - sizeof(struct fuse_out_header);
        if (len == 0)
            break;
        calls++;
        const char *p = out_body();
        size_t pos = 0;
        while (pos < len) {
            struct fuse_dirent d;
            memcpy(&d, p + pos, sizeof d);
            char name[256];
            memcpy(name, p + pos + FUSE_NAME_OFFSET, d.namelen);
            name[d.namelen] = '\0';
            int i;
            if (!strcmp(name, ".") || !strcmp(name, ".."))
                dots++;
            else if (sscanf(name, "file-with-a-longish-name-%d", &i) == 1 && i >= 0 && i < N) {
                if (seen[i]++)
                    dup++;
                total++;
            }
            off = d.off;
            pos += FUSE_DIRENT_SIZE(&d);
        }
    }
    CHECK(calls > 100);
    CHECK(dots == 2);
    CHECK(total == N);
    CHECK(dup == 0);

    /* Seeking back to an offset we handed out replays from there. */
    struct fuse_read_in rd = {.fh = fh, .offset = 0, .size = 4096};
    CHECK(CALL1(&fs, FUSE_READDIR, dir, &rd, sizeof rd) == 0);
    CHECK(last_len - sizeof(struct fuse_out_header) > 100);
    struct fuse_release_in rel = {.fh = fh};
    CHECK(CALL1(&fs, FUSE_RELEASEDIR, dir, &rel, sizeof rel) == 0);
    bbfs_destroy(&fs);
}

static void test_log(void) {
    current = "log lines";
    char *text = NULL;
    size_t textlen = 0;
    FILE *log = open_memstream(&text, &textlen);
    struct bbfs fs;
    setup(&fs, log);
    write_file("evil\nGETATTR #1 forged", "x");
    lookup(&fs, 1, "evil\nGETATTR #1 forged");
    CALL1(&fs, FUSE_LOOKUP, 1, "nope", 5);
    fflush(log);
    CHECK(strstr(text, "INIT") != NULL);
    CHECK(strstr(text, "name=\"evil\\x0aGETATTR #1 forged\"") != NULL);
    CHECK(strstr(text, "LOOKUP       #") != NULL);
    CHECK(strstr(text, "name=\"nope\" -> ENOENT\n") != NULL);
    int lines = 0;
    for (char *c = text; *c; c++)
        lines += *c == '\n';
    CHECK(lines == 3); /* INIT + two LOOKUPs: one line per request */
    bbfs_destroy(&fs);
    fclose(log);
    free(text);
}

int main(void) {
    if (!mkdtemp(tmproot)) {
        perror("mkdtemp");
        return 1;
    }
    test_node_table();
    test_dirent_packing();
    test_init();
    test_malformed();
    test_file_ops();
    test_interrupted_entry();
    test_readdir_paging();
    test_log();
    char cmd[600];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", tmproot);
    if (system(cmd) != 0)
        fprintf(stderr, "warning: could not remove %s\n", tmproot);
    printf("unit: %d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
