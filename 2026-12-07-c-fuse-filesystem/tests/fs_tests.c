/* End-to-end tests: mount bbfs for real and use it through ordinary syscalls.
 *
 *   tests/fs_tests ./bbfs
 *
 * Needs /dev/fuse and fusermount3. Runs as root for the ownership tests
 * (they switch to uid 1000 in a child); as another user those are skipped.
 */
#define _GNU_SOURCE
#include "check.h"

#include <dirent.h>
#include <fcntl.h>
#include <limits.h>
#include <pthread.h>
#include <stdint.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>

static const char *BBFS;
static char BASE[200], ROOT[256], MNT[256], LOG[256], REF[256];
static pid_t daemon_pid;

/* Rotating path buffers so a few can be live in one expression. */
static char *join(const char *dir, const char *rel)
{
    static __thread char bufs[8][PATH_MAX];
    static __thread int i;
    char *b = bufs[i++ % 8];
    snprintf(b, PATH_MAX, "%s/%s", dir, rel);
    return b;
}
#define M(rel) join(MNT, rel)
#define R(rel) join(ROOT, rel)

static int run(char *const argv[])
{
    pid_t p = fork();
    if (p == 0) {
        execvp(argv[0], argv);
        _exit(127);
    }
    int st;
    waitpid(p, &st, 0);
    return WIFEXITED(st) ? WEXITSTATUS(st) : 128;
}

static int is_mounted(const char *mnt, const char *other)
{
    struct stat a, b;
    return stat(mnt, &a) == 0 && stat(other, &b) == 0 && a.st_dev != b.st_dev;
}

static pid_t mount_bbfs(const char *root, const char *mnt, const char *log)
{
    char logopt[PATH_MAX + 8];
    snprintf(logopt, sizeof logopt, "log=%s", log);
    pid_t p = fork();
    if (p == 0) {
        execl(BBFS, BBFS, "-f", "-o", "allow_other", "-o", logopt, root, mnt, (char *)NULL);
        _exit(127);
    }
    for (int i = 0; i < 500; i++) {
        if (is_mounted(mnt, BASE))
            return p;
        int st;
        if (waitpid(p, &st, WNOHANG) == p) {
            fprintf(stderr, "bbfs exited before mounting\n");
            exit(2);
        }
        usleep(10000);
    }
    fprintf(stderr, "bbfs did not mount within 5 s\n");
    kill(p, SIGKILL);
    exit(2);
}

static int unmount_bbfs(const char *mnt, pid_t p)
{
    char *argv[] = { "fusermount3", "-u", (char *)mnt, NULL };
    int r = run(argv);
    int st = 0;
    waitpid(p, &st, 0);
    return r == 0 && WIFEXITED(st) && WEXITSTATUS(st) == 0 ? 0 : -1;
}

static void put(const char *path, const void *data, size_t n)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0);
    if (fd < 0)
        return;
    CHECK_EQ(write(fd, data, n), (long long)n);
    close(fd);
}

/* Reads a whole file into a malloc'd buffer; returns length or -1. */
static ssize_t slurp(const char *path, char **out)
{
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return -1;
    size_t cap = 4096, len = 0;
    char *buf = malloc(cap);
    for (;;) {
        if (len == cap)
            buf = realloc(buf, cap *= 2);
        ssize_t n = read(fd, buf + len, cap - len);
        if (n <= 0)
            break;
        len += (size_t)n;
    }
    close(fd);
    *out = buf;
    return (ssize_t)len;
}

static uint64_t rng_state = 0x9e3779b97f4a7c15ULL;
static uint64_t rnd(void)
{
    rng_state ^= rng_state << 13;
    rng_state ^= rng_state >> 7;
    rng_state ^= rng_state << 17;
    return rng_state;
}

/* ------------------------------------------------------------------------ */

static void test_roundtrip(void)
{
    put(M("hello.txt"), "hello, fuse\n", 12);
    char *b;
    CHECK_EQ(slurp(R("hello.txt"), &b), 12);
    CHECK(memcmp(b, "hello, fuse\n", 12) == 0);
    free(b);
    put(R("from-root.txt"), "written underneath", 18);
    CHECK_EQ(slurp(M("from-root.txt"), &b), 18);   /* no stale cache */
    CHECK(memcmp(b, "written underneath", 18) == 0);
    free(b);
}

static void test_large_file(void)
{
    const size_t size = 8u << 20;
    char *data = malloc(size);
    for (size_t i = 0; i < size; i += 8) {
        uint64_t v = rnd();
        memcpy(data + i, &v, 8);
    }
    int fd = open(M("big.bin"), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0);
    for (size_t off = 0; off < size;) {   /* odd chunk size: crosses page edges */
        size_t n = size - off < 7777 ? size - off : 7777;
        ssize_t w = write(fd, data + off, n);
        CHECK(w > 0);
        if (w <= 0)
            break;
        off += (size_t)w;
    }
    close(fd);

    char *back;
    CHECK_EQ(slurp(R("big.bin"), &back), (long long)size);
    CHECK(memcmp(back, data, size) == 0);
    free(back);

    fd = open(M("big.bin"), O_RDONLY);
    char buf[5000];
    int same = 1;
    for (int i = 0; i < 200; i++) {
        off_t off = (off_t)(rnd() % (size - sizeof buf));
        if (pread(fd, buf, sizeof buf, off) != (ssize_t)sizeof buf ||
            memcmp(buf, data + off, sizeof buf) != 0)
            same = 0;
    }
    CHECK(same);
    CHECK_EQ(pread(fd, buf, sizeof buf, (off_t)size), 0);   /* EOF */
    close(fd);
    free(data);
}

static void test_errors(void)
{
    CHECK_ERR(open(M("nope"), O_RDONLY), ENOENT);
    CHECK_ERR(open(M("nodir/file"), O_RDONLY | O_CREAT, 0644), ENOENT);
    CHECK(mkdir(M("dir"), 0755) == 0);
    CHECK_ERR(mkdir(M("dir"), 0755), EEXIST);
    put(M("dir/x"), "x", 1);
    CHECK_ERR(rmdir(M("dir")), ENOTEMPTY);
    CHECK_ERR(unlink(M("dir")), EISDIR);
    CHECK_ERR(rmdir(M("dir/x")), ENOTDIR);
    CHECK_ERR(open(M("dir/x/y"), O_RDONLY), ENOTDIR);
    CHECK_ERR(open(M("dir"), O_WRONLY), EISDIR);
    CHECK_ERR(open(M("dir/x"), O_RDONLY | O_CREAT | O_EXCL, 0644), EEXIST);
}

static void test_rename(void)
{
    put(M("r1"), "one", 3);
    put(M("r2"), "two", 3);
    CHECK(rename(M("r1"), M("dir/moved")) == 0);
    CHECK(access(R("r1"), F_OK) == -1 && access(R("dir/moved"), F_OK) == 0);

    CHECK_ERR(renameat2(AT_FDCWD, M("dir/moved"), AT_FDCWD, M("r2"), RENAME_NOREPLACE), EEXIST);
    CHECK(renameat2(AT_FDCWD, M("dir/moved"), AT_FDCWD, M("r2"), RENAME_EXCHANGE) == 0);
    char *b;
    CHECK(slurp(R("r2"), &b) == 3 && memcmp(b, "one", 3) == 0);
    free(b);
    CHECK(slurp(R("dir/moved"), &b) == 3 && memcmp(b, "two", 3) == 0);
    free(b);

    CHECK(mkdir(M("rd"), 0755) == 0);
    CHECK_ERR(rename(M("rd"), M("rd/inside")), EINVAL);   /* into itself */
    CHECK(rename(M("r2"), M("dir/moved")) == 0);          /* replace */
    CHECK(slurp(M("dir/moved"), &b) == 3 && memcmp(b, "one", 3) == 0);
    free(b);
}

static void test_hard_links(void)
{
    put(M("orig"), "linked", 6);
    CHECK(link(M("orig"), M("dir/alias")) == 0);
    struct stat a, b, under;
    CHECK(stat(M("orig"), &a) == 0 && stat(M("dir/alias"), &b) == 0);
    CHECK(stat(R("orig"), &under) == 0);
    CHECK_EQ(a.st_nlink, 2);
    CHECK_EQ(a.st_ino, b.st_ino);        /* use_ino: same inode through the mount */
    CHECK_EQ(a.st_ino, under.st_ino);    /* and it is the backing inode */
    CHECK_ERR(link(M("dir"), M("dirlink")), EPERM);
}

static void test_symlinks(void)
{
    put(M("dir/target"), "via link", 8);
    CHECK(symlink("dir/target", M("ln")) == 0);
    CHECK(symlink("../orig", M("dir/up")) == 0);
    CHECK(symlink("missing", M("dangling")) == 0);

    char buf[64] = { 0 };
    CHECK_EQ(readlink(M("ln"), buf, sizeof buf), 10);
    CHECK(strcmp(buf, "dir/target") == 0);
    CHECK_EQ(readlink(R("ln"), buf, sizeof buf), 10);   /* stored verbatim */

    struct stat st;
    CHECK(lstat(M("ln"), &st) == 0 && S_ISLNK(st.st_mode) && st.st_size == 10);
    CHECK(stat(M("ln"), &st) == 0 && S_ISREG(st.st_mode) && st.st_size == 8);
    char *b;
    CHECK(slurp(M("ln"), &b) == 8 && memcmp(b, "via link", 8) == 0);
    free(b);
    CHECK(slurp(M("dir/up"), &b) == 6);
    free(b);
    CHECK_ERR(open(M("dangling"), O_RDONLY), ENOENT);

    /* readlink with a small buffer truncates like the real syscall. */
    char small[4];
    CHECK_EQ(readlink(M("ln"), small, sizeof small), 4);
    CHECK(memcmp(small, "dir/", 4) == 0);
}

static void test_attributes(void)
{
    struct stat st;
    put(M("attrs"), "0123456789", 10);
    CHECK(chmod(M("attrs"), 0640) == 0);
    CHECK(stat(R("attrs"), &st) == 0 && (st.st_mode & 07777) == 0640);

    if (geteuid() == 0) {
        CHECK(chown(M("attrs"), 1234, 5678) == 0);
        CHECK(stat(R("attrs"), &st) == 0 && st.st_uid == 1234 && st.st_gid == 5678);
        CHECK(chown(M("attrs"), 0, 0) == 0);
    }

    CHECK(truncate(M("attrs"), 4) == 0);
    CHECK(stat(R("attrs"), &st) == 0 && st.st_size == 4);
    CHECK(truncate(M("attrs"), 100000) == 0);
    CHECK(stat(M("attrs"), &st) == 0 && st.st_size == 100000);

    struct timespec ts[2] = { { 1000000000, 123456789 }, { 1234567890, 987654321 } };
    CHECK(utimensat(AT_FDCWD, M("attrs"), ts, 0) == 0);
    CHECK(stat(R("attrs"), &st) == 0);
    CHECK_EQ(st.st_atim.tv_sec, 1000000000);
    CHECK_EQ(st.st_mtim.tv_sec, 1234567890);
    CHECK_EQ(st.st_mtim.tv_nsec, 987654321);

    /* touch -h: change a symlink's own times, not its target's. */
    struct timespec lts[2] = { { 42, 0 }, { 42, 0 } };
    CHECK(utimensat(AT_FDCWD, M("ln"), lts, AT_SYMLINK_NOFOLLOW) == 0);
    CHECK(lstat(R("ln"), &st) == 0 && st.st_mtim.tv_sec == 42);
    CHECK(stat(R("dir/target"), &st) == 0 && st.st_mtim.tv_sec != 42);

    /* ftruncate and fchmod on an open file arrive with a file handle. */
    int fd = open(M("attrs"), O_RDWR);
    CHECK(ftruncate(fd, 7) == 0);
    CHECK(fchmod(fd, 0600) == 0);
    close(fd);
    CHECK(stat(R("attrs"), &st) == 0 && st.st_size == 7 && (st.st_mode & 07777) == 0600);
}

static void test_umask(void)
{
    struct stat st;
    mode_t old = umask(0);
    int fd = open(M("m666"), O_CREAT | O_WRONLY, 0666);
    close(fd);
    CHECK(stat(R("m666"), &st) == 0 && (st.st_mode & 0777) == 0666);
    umask(077);
    fd = open(M("m600"), O_CREAT | O_WRONLY, 0666);
    close(fd);
    CHECK(stat(R("m600"), &st) == 0 && (st.st_mode & 0777) == 0600);
    umask(022);
    CHECK(mkdir(M("d755"), 0777) == 0);
    CHECK(stat(R("d755"), &st) == 0 && (st.st_mode & 0777) == 0755);
    umask(old);
}

static int count_hidden(const char *dir)
{
    DIR *d = opendir(dir);
    int n = 0;
    struct dirent *e;
    while ((e = readdir(d)))
        if (strncmp(e->d_name, ".fuse_hidden", 12) == 0)
            n++;
    closedir(d);
    return n;
}

static void test_unlink_while_open(void)
{
    CHECK(mkdir(M("ghosts"), 0755) == 0);
    int fd = open(M("ghosts/ghost"), O_RDWR | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0);
    CHECK_EQ(write(fd, "still here", 10), 10);
    CHECK(unlink(M("ghosts/ghost")) == 0);
    CHECK_ERR(access(M("ghosts/ghost"), F_OK), ENOENT);

    /* libfuse renamed it to .fuse_hiddenXXXX instead of unlinking it. */
    CHECK_EQ(count_hidden(R("ghosts")), 1);
    /* The known wart: the directory is not empty while the file is open. */
    CHECK_ERR(rmdir(M("ghosts")), ENOTEMPTY);

    char buf[16] = { 0 };
    CHECK_EQ(pread(fd, buf, sizeof buf, 0), 10);
    CHECK(memcmp(buf, "still here", 10) == 0);
    struct stat st;
    CHECK(fstat(fd, &st) == 0 && st.st_size == 10);
    CHECK_EQ(pwrite(fd, "!", 1, 10), 1);
    CHECK(ftruncate(fd, 5) == 0);
    CHECK(fstat(fd, &st) == 0 && st.st_size == 5);
    CHECK(close(fd) == 0);

    /* release() ran: the hidden file is gone and the directory is empty. */
    for (int i = 0; i < 100 && count_hidden(R("ghosts")); i++)
        usleep(10000);         /* release is asynchronous to close(2) */
    CHECK_EQ(count_hidden(R("ghosts")), 0);
    CHECK(rmdir(M("ghosts")) == 0);
}

static void test_big_directory(void)
{
    const int n = 3000;
    CHECK(mkdir(M("many"), 0755) == 0);
    char name[64];
    for (int i = 0; i < n; i++) {
        snprintf(name, sizeof name, "many/file-%05d", i);
        int fd = open(M(name), O_CREAT | O_WRONLY, 0644);
        if (fd >= 0)
            close(fd);
    }
    char *seen = calloc((size_t)n, 1);
    int total = 0, dups = 0, dots = 0;
    DIR *d = opendir(M("many"));
    CHECK(d != NULL);
    struct dirent *e;
    while (d && (e = readdir(d))) {
        int k;
        if (strcmp(e->d_name, ".") == 0 || strcmp(e->d_name, "..") == 0) {
            dots++;
            continue;
        }
        if (sscanf(e->d_name, "file-%d", &k) == 1 && k >= 0 && k < n) {
            if (seen[k]++)
                dups++;
            total++;
        }
    }
    /* Rewind and read again: seekdir(0) must restart cleanly. */
    int again = 0;
    if (d) {
        rewinddir(d);
        while ((e = readdir(d)))
            again++;
        closedir(d);
    }
    CHECK_EQ(total, n);
    CHECK_EQ(dups, 0);
    CHECK_EQ(dots, 2);
    CHECK_EQ(again, n + 2);
    free(seen);
}

static void test_xattrs(void)
{
    put(M("xa"), "x", 1);
    if (setxattr(R("xa"), "user.probe", "1", 1, 0) != 0 && errno == ENOTSUP) {
        printf("  (backing fs has no user xattrs; skipped)\n");
        return;
    }
    removexattr(R("xa"), "user.probe");
    CHECK(setxattr(M("xa"), "user.colour", "blue\0green", 10, XATTR_CREATE) == 0);
    CHECK_ERR(setxattr(M("xa"), "user.colour", "red", 3, XATTR_CREATE), EEXIST);
    char buf[64];
    CHECK_EQ(getxattr(R("xa"), "user.colour", buf, sizeof buf), 10);
    CHECK(memcmp(buf, "blue\0green", 10) == 0);
    CHECK_EQ(getxattr(M("xa"), "user.colour", NULL, 0), 10);   /* size query */
    ssize_t n = listxattr(M("xa"), buf, sizeof buf);
    CHECK(n > 0 && memmem(buf, (size_t)n, "user.colour", 12) != NULL);
    CHECK(removexattr(M("xa"), "user.colour") == 0);
    CHECK_ERR(getxattr(M("xa"), "user.colour", buf, sizeof buf), ENODATA);
}

static void test_sparse_and_fallocate(void)
{
    int fd = open(M("sparse"), O_RDWR | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0);
    CHECK_EQ(pwrite(fd, "x", 1, 1 << 20), 1);
    off_t data = lseek(fd, 0, SEEK_DATA);
    off_t hole = lseek(fd, 0, SEEK_HOLE);
    CHECK(data > 0 && data <= (1 << 20));   /* the hole was passed through */
    CHECK_EQ(hole, 0);
    CHECK_ERR(lseek(fd, (2 << 20), SEEK_DATA), ENXIO);
    close(fd);

    fd = open(M("prealloc"), O_RDWR | O_CREAT | O_TRUNC, 0644);
    CHECK(fallocate(fd, 0, 0, 40960) == 0);
    struct stat st;
    CHECK(stat(R("prealloc"), &st) == 0 && st.st_size == 40960 && st.st_blocks >= 80);
    CHECK(fallocate(fd, FALLOC_FL_KEEP_SIZE, 40960, 40960) == 0);
    CHECK(stat(R("prealloc"), &st) == 0 && st.st_size == 40960);
    close(fd);
}

static void test_append_and_copy_range(void)
{
    int a = open(M("log.txt"), O_WRONLY | O_CREAT | O_APPEND | O_TRUNC, 0644);
    int b = open(M("log.txt"), O_WRONLY | O_APPEND);
    CHECK_EQ(write(a, "AAA", 3), 3);
    CHECK_EQ(write(b, "BBB", 3), 3);
    CHECK_EQ(write(a, "CCC", 3), 3);
    close(a);
    close(b);
    char *buf;
    CHECK(slurp(R("log.txt"), &buf) == 9 && memcmp(buf, "AAABBBCCC", 9) == 0);
    free(buf);

    char *src;
    ssize_t n = slurp(M("big.bin"), &src);
    int in = open(M("big.bin"), O_RDONLY);
    int out = open(M("copy.bin"), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    ssize_t total = 0, c;
    while ((c = copy_file_range(in, NULL, out, NULL, 1 << 20, 0)) > 0)
        total += c;
    close(in);
    close(out);
    CHECK_EQ(total, n);
    char *dst;
    CHECK_EQ(slurp(R("copy.bin"), &dst), n);
    CHECK(n > 0 && memcmp(src, dst, (size_t)n) == 0);
    free(src);
    free(dst);
}

static void test_statfs(void)
{
    struct statvfs a, b;
    CHECK(statvfs(MNT, &a) == 0 && statvfs(ROOT, &b) == 0);
    CHECK_EQ(a.f_bsize, b.f_bsize);
    CHECK_EQ(a.f_blocks, b.f_blocks);
}

static void test_evil_names(void)
{
    put(M("evil\nfake = 0"), "e", 1);
    put(M("esc\x1b[2J"), "e", 1);
    CHECK(access(R("evil\nfake = 0"), F_OK) == 0);
}

/* Ownership and permission checks run as an unprivileged user in a child.
 * Needs root (to switch user) and -o allow_other (to let uid 1000 in). */
static void test_other_user(void)
{
    if (geteuid() != 0) {
        printf("  (not root; skipped)\n");
        return;
    }
    CHECK(mkdir(M("shared"), 0777) == 0);
    CHECK(chmod(M("shared"), 0777) == 0);
    put(M("shared/rootonly"), "secret", 6);
    CHECK(chmod(M("shared/rootonly"), 0600) == 0);
    CHECK(mkdir(M("sgid"), 0777) == 0);
    CHECK(chown(M("sgid"), 0, 4321) == 0);
    CHECK(chmod(M("sgid"), 02777) == 0);

    pid_t p = fork();
    if (p == 0) {
        if (setgid(1000) || setuid(1000))
            _exit(10);
        int fd = open(M("shared/rootonly"), O_RDONLY);
        if (fd >= 0 || errno != EACCES)
            _exit(11);                 /* default_permissions denied it */
        fd = open(M("shared/mine"), O_CREAT | O_WRONLY, 0644);
        if (fd < 0)
            _exit(12);
        close(fd);
        if (mkdir(M("shared/mydir"), 0755) != 0)
            _exit(13);
        if (symlink("mine", M("shared/mylink")) != 0)
            _exit(14);
        fd = open(M("sgid/inherits"), O_CREAT | O_WRONLY, 0644);
        if (fd < 0)
            _exit(15);
        close(fd);
        if (chmod(M("shared/rootonly"), 0666) == 0 || errno != EPERM)
            _exit(16);
        _exit(0);
    }
    int st;
    waitpid(p, &st, 0);
    CHECK(WIFEXITED(st));
    CHECK_EQ(WEXITSTATUS(st), 0);

    struct stat s;
    CHECK(stat(R("shared/mine"), &s) == 0 && s.st_uid == 1000 && s.st_gid == 1000);
    CHECK(stat(R("shared/mydir"), &s) == 0 && s.st_uid == 1000 && s.st_gid == 1000);
    CHECK(lstat(R("shared/mylink"), &s) == 0 && s.st_uid == 1000);
    CHECK(stat(R("sgid/inherits"), &s) == 0 && s.st_uid == 1000 && s.st_gid == 4321);
}

struct worker {
    int id;
    int ok;
};

static void *writer(void *arg)
{
    struct worker *w = arg;
    char name[32], block[4096];
    snprintf(name, sizeof name, "conc-%d", w->id);
    memset(block, 'a' + w->id, sizeof block);
    int fd = open(M(name), O_RDWR | O_CREAT | O_TRUNC, 0644);
    w->ok = fd >= 0;
    for (int i = 0; i < 256 && w->ok; i++)
        if (write(fd, block, sizeof block) != (ssize_t)sizeof block)
            w->ok = 0;
    for (int i = 0; i < 256 && w->ok; i++) {
        char back[4096];
        if (pread(fd, back, sizeof back, (off_t)i * 4096) != 4096 ||
            memcmp(back, block, sizeof back) != 0)
            w->ok = 0;
    }
    close(fd);
    return NULL;
}

static void test_concurrent_writers(void)
{
    pthread_t t[8];
    struct worker w[8];
    for (int i = 0; i < 8; i++) {
        w[i] = (struct worker){ .id = i };
        pthread_create(&t[i], NULL, writer, &w[i]);
    }
    for (int i = 0; i < 8; i++) {
        pthread_join(t[i], NULL);
        CHECK(w[i].ok);
    }
    struct stat st;
    CHECK(stat(R("conc-7"), &st) == 0 && st.st_size == 1 << 20);
}

/* ---------------------------------------------------------------------------
 * Differential test: run the same random operations in the mount and in a
 * plain directory, and require identical results, errno for errno, plus an
 * identical tree at the end. */

static const char *fz_names[] = { "a", "b", "c", "x/a", "x/b", "y", "y/a", "x/y" };
#define NNAMES (int)(sizeof fz_names / sizeof fz_names[0])

static long long do_op(const char *dir, int op, int n1, int n2, uint64_t arg, char *out, size_t *outn)
{
    char p1[PATH_MAX], p2[PATH_MAX];
    snprintf(p1, sizeof p1, "%s/%s", dir, fz_names[n1]);
    snprintf(p2, sizeof p2, "%s/%s", dir, fz_names[n2]);
    long long r = 0;
    int fd;
    struct stat st;
    char buf[300];
    *outn = 0;
    errno = 0;
    switch (op) {
    case 0: /* write some bytes at an offset */
        fd = open(p1, O_WRONLY | O_CREAT, 0644);
        if (fd < 0) { r = -1; break; }
        memset(buf, (int)('A' + arg % 26), sizeof buf);
        r = pwrite(fd, buf, 1 + arg % 299, (off_t)(arg >> 8) % 2000);
        close(fd);
        break;
    case 1: r = truncate(p1, (off_t)(arg % 3000)); break;
    case 2: r = unlink(p1); break;
    case 3: r = mkdir(p1, 0755); break;
    case 4: r = rmdir(p1); break;
    case 5: r = rename(p1, p2); break;
    case 6: r = renameat2(AT_FDCWD, p1, AT_FDCWD, p2, RENAME_NOREPLACE); break;
    case 7: r = renameat2(AT_FDCWD, p1, AT_FDCWD, p2, RENAME_EXCHANGE); break;
    case 8: r = link(p1, p2); break;
    case 9: r = symlink(fz_names[n2], p1); break;
    case 10: /* read the whole file */
        fd = open(p1, O_RDONLY);
        if (fd < 0) { r = -1; break; }
        r = read(fd, out, 6000);
        if (r > 0) *outn = (size_t)r;
        close(fd);
        break;
    default: /* lstat: type, size, link count */
        r = lstat(p1, &st);
        if (r == 0) {
            *outn = (size_t)snprintf(out, 6000, "%o %lld %lu", (unsigned)(st.st_mode & S_IFMT),
                                     S_ISDIR(st.st_mode) ? 0LL : (long long)st.st_size,
                                     S_ISDIR(st.st_mode) ? 0UL : (unsigned long)st.st_nlink);
        }
        break;
    }
    return r < 0 ? -errno : r;
}

/* Appends a canonical listing of a tree (names, types, sizes, contents). */
static void describe(const char *dir, const char *rel, char **acc, size_t *len)
{
    char path[PATH_MAX];
    snprintf(path, sizeof path, "%s%s%s", dir, *rel ? "/" : "", rel);
    struct dirent **list;
    int n = scandir(path, &list, NULL, alphasort);
    for (int i = 0; i < n; i++) {
        const char *nm = list[i]->d_name;
        if (strcmp(nm, ".") && strcmp(nm, "..")) {
            char sub[PATH_MAX], full[PATH_MAX * 2], line[PATH_MAX * 2 + 64];
            snprintf(sub, sizeof sub, "%s%s%s", rel, *rel ? "/" : "", nm);
            snprintf(full, sizeof full, "%s/%s", dir, sub);
            struct stat st;
            lstat(full, &st);
            int k = snprintf(line, sizeof line, "%s %o %lld\n", sub, (unsigned)(st.st_mode & S_IFMT),
                             S_ISDIR(st.st_mode) ? 0LL : (long long)st.st_size);
            *acc = realloc(*acc, *len + (size_t)k + 1);
            memcpy(*acc + *len, line, (size_t)k + 1);
            *len += (size_t)k;
            if (S_ISDIR(st.st_mode))
                describe(dir, sub, acc, len);
        }
        free(list[i]);
    }
    if (n >= 0)
        free(list);
}

static void test_differential(void)
{
    char mdir[PATH_MAX], rdir[PATH_MAX];
    snprintf(mdir, sizeof mdir, "%s/fz", MNT);
    snprintf(rdir, sizeof rdir, "%s/fz", REF);
    CHECK(mkdir(mdir, 0755) == 0 && mkdir(rdir, 0755) == 0);
    rng_state = 12345;
    static char out1[6000], out2[6000];
    int mismatches = 0;
    const int ops = 4000;
    for (int i = 0; i < ops; i++) {
        int op = (int)(rnd() % 12), n1 = (int)(rnd() % NNAMES), n2 = (int)(rnd() % NNAMES);
        uint64_t arg = rnd();
        size_t l1, l2;
        long long r1 = do_op(mdir, op, n1, n2, arg, out1, &l1);
        long long r2 = do_op(rdir, op, n1, n2, arg, out2, &l2);
        if (r1 != r2 || l1 != l2 || memcmp(out1, out2, l1) != 0) {
            if (mismatches++ < 5)
                fprintf(stderr, "  op %d #%d(%s, %s): mount=%lld ref=%lld\n", i, op,
                        fz_names[n1], fz_names[n2], r1, r2);
        }
    }
    CHECK_EQ(mismatches, 0);

    char *t1 = NULL, *t2 = NULL;
    size_t s1 = 0, s2 = 0;
    describe(mdir, "", &t1, &s1);
    describe(rdir, "", &t2, &s2);
    CHECK(s1 == s2 && (s1 == 0 || memcmp(t1, t2, s1) == 0));
    printf("  %d random ops, final tree %zu bytes of listing\n", ops, s1);
    free(t1);
    free(t2);
}

/* ------------------------------------------------------------------------ */

/* Every line of the log is one complete record. */
static void check_log(void)
{
    FILE *f = fopen(LOG, "r");
    CHECK(f != NULL);
    if (!f)
        return;
    char *line = NULL;
    size_t cap = 0;
    ssize_t n;
    long lines = 0, calls = 0, bad = 0, forged = 0, evil = 0, writes = 0, errs = 0;
    while ((n = getline(&line, &cap, f)) > 0) {
        lines++;
        int ts = n > 28 && line[4] == '-' && line[10] == 'T' && line[26] == 'Z';
        int call = strstr(line, "Z [pid ") != NULL;
        if (!ts)
            bad++;
        if (call) {
            calls++;
            if (!strstr(line, ") = ") && !strstr(line, ") -> "))
                bad++;
        }
        if (strncmp(line, "fake", 4) == 0)
            forged++;
        if (strstr(line, "evil\\nfake = 0"))
            evil++;
        if (strstr(line, "esc\\x1b[2J"))
            evil++;
        if (strstr(line, "] write(\"@/conc-"))
            writes++;
        if (strstr(line, "= -ENOENT"))
            errs++;
    }
    free(line);
    fclose(f);
    printf("  log: %ld lines, %ld calls, %ld conc writes, %ld ENOENT\n", lines, calls, writes, errs);
    CHECK_EQ(bad, 0);
    CHECK_EQ(forged, 0);
    CHECK(evil >= 2);
    CHECK(writes >= 8);     /* the kernel may merge 4 KiB writes, but each thread wrote */
    CHECK(errs > 0);
}

static void test_overlay_mode(void)
{
    /* bbfs DIR DIR: rootfd is opened before the mount hides the directory. */
    char dir[PATH_MAX], log[PATH_MAX];
    snprintf(dir, sizeof dir, "%s/overlay", BASE);
    snprintf(log, sizeof log, "%s/overlay.log", BASE);
    mkdir(dir, 0755);
    char file[PATH_MAX + 16];
    snprintf(file, sizeof file, "%s/note", dir);
    put(file, "before", 6);

    pid_t p = mount_bbfs(dir, dir, log);
    char *b;
    CHECK(slurp(file, &b) == 6 && memcmp(b, "before", 6) == 0);
    free(b);
    put(file, "during", 6);
    CHECK(unmount_bbfs(dir, p) == 0);

    CHECK(slurp(file, &b) == 6 && memcmp(b, "during", 6) == 0);
    free(b);
    CHECK(slurp(log, &b) > 0 && strstr(b, "open(\"/note\"") != NULL);
    free(b);
}

static void test_refuses_mount_inside_root(void)
{
    char sub[PATH_MAX];
    snprintf(sub, sizeof sub, "%s/inside", ROOT);
    mkdir(sub, 0755);
    char *argv[] = { (char *)BBFS, "-f", ROOT, sub, NULL };
    int devnull = open("/dev/null", O_WRONLY);
    int saved = dup(2);
    dup2(devnull, 2);
    int r = run(argv);
    dup2(saved, 2);
    close(saved);
    close(devnull);
    CHECK_EQ(r, 1);
    CHECK(!is_mounted(sub, ROOT));
}

int main(int argc, char **argv)
{
    if (argc != 2) {
        fprintf(stderr, "usage: %s path/to/bbfs\n", argv[0]);
        return 2;
    }
    BBFS = realpath(argv[1], NULL);
    if (!BBFS) {
        perror(argv[1]);
        return 2;
    }
    snprintf(BASE, sizeof BASE, "/tmp/bbfs-fs-XXXXXX");
    if (!mkdtemp(BASE)) {
        perror("mkdtemp");
        return 2;
    }
    chmod(BASE, 0755);   /* uid 1000 must be able to reach the mount */
    snprintf(ROOT, sizeof ROOT, "%s/root", BASE);
    snprintf(MNT, sizeof MNT, "%s/mnt", BASE);
    snprintf(LOG, sizeof LOG, "%s/bbfs.log", BASE);
    snprintf(REF, sizeof REF, "%s/ref", BASE);
    mkdir(ROOT, 0755);
    mkdir(MNT, 0755);
    mkdir(REF, 0755);
    umask(022);

    daemon_pid = mount_bbfs(ROOT, MNT, LOG);
    RUN(test_roundtrip);
    RUN(test_large_file);
    RUN(test_errors);
    RUN(test_rename);
    RUN(test_hard_links);
    RUN(test_symlinks);
    RUN(test_attributes);
    RUN(test_umask);
    RUN(test_unlink_while_open);
    RUN(test_big_directory);
    RUN(test_xattrs);
    RUN(test_sparse_and_fallocate);
    RUN(test_append_and_copy_range);
    RUN(test_statfs);
    RUN(test_evil_names);
    RUN(test_other_user);
    RUN(test_concurrent_writers);
    RUN(test_differential);
    int um = unmount_bbfs(MNT, daemon_pid);
    CHECK_EQ(um, 0);
    printf("%-34s %s\n", "unmount, daemon exit 0", um == 0 ? "ok" : "FAILED");
    RUN(check_log);
    RUN(test_overlay_mode);
    RUN(test_refuses_mount_inside_root);

    char cmd[PATH_MAX];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", BASE);
    if (checks_failed == 0 && system(cmd) != 0)
        fprintf(stderr, "could not remove %s\n", BASE);
    else if (checks_failed)
        fprintf(stderr, "left %s for inspection\n", BASE);
    return checks_report();
}
