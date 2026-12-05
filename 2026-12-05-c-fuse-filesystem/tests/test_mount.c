/* test_mount.c - end-to-end tests: mount bbfs for real and use it through
 * ordinary system calls, checking results against the backing directory.
 *
 * usage: test_mount ./bbfs     (needs root or CAP_SYS_ADMIN, and /dev/fuse)
 * Exit status: 0 pass, 1 fail, 77 skipped. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>

static int failures, checks;
static const char *current;

#define CHECK(cond)                                                                   \
    do {                                                                              \
        checks++;                                                                     \
        if (!(cond)) {                                                                \
            failures++;                                                               \
            fprintf(stderr, "  FAIL [%s] %s:%d: %s (errno: %s)\n", current, __FILE__, \
                    __LINE__, #cond, strerror(errno));                                \
        }                                                                             \
    } while (0)

static char base[PATH_MAX], root[PATH_MAX], mnt[PATH_MAX], logpath[PATH_MAX];
static const char *bbfs_bin;

/* M("x") is x inside the mount, R("x") the same file in the backing dir.
 * Each call returns a fresh slot from a small ring so several fit in one
 * expression. */
static const char *pathf(const char *dir, const char *fmt, va_list ap)
{
    static char ring[16][PATH_MAX];
    static int next;
    char rel[PATH_MAX];
    vsnprintf(rel, sizeof rel, fmt, ap);
    char *out = ring[next++ % 16];
    snprintf(out, PATH_MAX, "%s/%s", dir, rel);
    return out;
}
static const char *M(const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    const char *p = pathf(mnt, fmt, ap);
    va_end(ap);
    return p;
}
static const char *R(const char *fmt, ...)
{
    va_list ap;
    va_start(ap, fmt);
    const char *p = pathf(root, fmt, ap);
    va_end(ap);
    return p;
}

static int write_file(const char *path, const char *data)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0)
        return -1;
    ssize_t n = write(fd, data, strlen(data));
    close(fd);
    return n == (ssize_t)strlen(data) ? 0 : -1;
}

/* Read a whole (small) file into a static buffer; NULL on error. */
static const char *read_file(const char *path)
{
    static char buf[2][65536];
    static int which;
    char *b = buf[which++ % 2];
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return NULL;
    ssize_t n = read(fd, b, sizeof buf[0] - 1);
    close(fd);
    if (n < 0)
        return NULL;
    b[n] = '\0';
    return b;
}

/* The log grows past read_file's buffer, so search it as a whole. */
static int log_contains(const char *needle)
{
    FILE *f = fopen(logpath, "r");
    if (!f)
        return 0;
    char *data = NULL;
    size_t len = 0;
    FILE *mem = open_memstream(&data, &len);
    char chunk[65536];
    size_t n;
    while ((n = fread(chunk, 1, sizeof chunk, f)) > 0)
        fwrite(chunk, 1, n, mem);
    fclose(f);
    fclose(mem);
    int found = data && strstr(data, needle) != NULL;
    free(data);
    return found;
}

static int is_mounted(void)
{
    struct stat a, b;
    return stat(mnt, &a) == 0 && stat(base, &b) == 0 && a.st_dev != b.st_dev;
}

static pid_t start_daemon(const char *timeout)
{
    pid_t pid = fork();
    if (pid == 0) {
        execl(bbfs_bin, bbfs_bin, "-f", "-t", timeout, "-l", logpath, root, mnt, (char *)NULL);
        perror("exec bbfs");
        _exit(127);
    }
    for (int i = 0; i < 500 && !is_mounted(); i++) {
        int st;
        if (waitpid(pid, &st, WNOHANG) == pid) {
            fprintf(stderr, "bbfs exited before mounting (status %d)\n", st);
            return -1;
        }
        usleep(10000);
    }
    return is_mounted() ? pid : -1;
}

/* Returns the daemon's exit status, or -1 on a signal/timeout. */
static int wait_daemon(pid_t pid)
{
    for (int i = 0; i < 500; i++) {
        int st;
        if (waitpid(pid, &st, WNOHANG) == pid)
            return WIFEXITED(st) ? WEXITSTATUS(st) : -1;
        usleep(10000);
    }
    kill(pid, SIGKILL);
    waitpid(pid, NULL, 0);
    return -1;
}

static int names_in(const char *dir, char names[][64], int max)
{
    DIR *d = opendir(dir);
    if (!d)
        return -1;
    int n = 0;
    struct dirent *e;
    while ((e = readdir(d)) && n < max)
        if (strcmp(e->d_name, ".") && strcmp(e->d_name, ".."))
            snprintf(names[n++], 64, "%s", e->d_name);
    closedir(d);
    qsort(names, (size_t)n, 64, (int (*)(const void *, const void *))strcmp);
    return n;
}

/* ---- tests ---------------------------------------------------------------- */

static void t_listing_matches_backing(void)
{
    char a[64][64], b[64][64];
    int na = names_in(mnt, a, 64), nb = names_in(root, b, 64);
    CHECK(na == nb && na >= 2);
    int same = na == nb;
    for (int i = 0; same && i < na; i++)
        same = strcmp(a[i], b[i]) == 0;
    CHECK(same);
}

static void t_read_seeded_file(void)
{
    const char *s = read_file(M("seed.txt"));
    CHECK(s && strcmp(s, "seeded\n") == 0);
    s = read_file(M("seeddir/inner.txt"));
    CHECK(s && strcmp(s, "inner\n") == 0);
}

static void t_create_write_lands_in_backing(void)
{
    CHECK(write_file(M("new.txt"), "through the mount\n") == 0);
    const char *s = read_file(R("new.txt"));
    CHECK(s && strcmp(s, "through the mount\n") == 0);
    struct stat st;
    CHECK(stat(M("new.txt"), &st) == 0 && st.st_size == 18 && S_ISREG(st.st_mode));
    CHECK((st.st_mode & 0777) == 0644);

    /* The kernel applies the caller's umask before sending CREATE; the
     * daemon must not apply its own on top. */
    mode_t old = umask(0);
    int fd = open(M("open-to-all"), O_CREAT | O_WRONLY, 0666);
    umask(old);
    CHECK(fd >= 0);
    close(fd);
    CHECK(stat(R("open-to-all"), &st) == 0 && (st.st_mode & 0777) == 0666);
}

static void t_errors(void)
{
    struct stat st;
    errno = 0;
    CHECK(stat(M("nope"), &st) < 0 && errno == ENOENT);
    errno = 0;
    CHECK(open(M("seed.txt"), O_WRONLY | O_CREAT | O_EXCL, 0644) < 0 && errno == EEXIST);
    errno = 0;
    CHECK(mkdir(M("seeddir"), 0755) < 0 && errno == EEXIST);
    errno = 0;
    CHECK(rmdir(M("seeddir")) < 0 && errno == ENOTEMPTY);
    errno = 0;
    CHECK(unlink(M("seeddir")) < 0 && (errno == EISDIR || errno == EPERM));
    errno = 0;
    CHECK(open(M("seed.txt/x"), O_RDONLY) < 0 && errno == ENOTDIR);
}

/* Random-offset writes larger than max_write (128 KiB), so the kernel splits
 * them into several WRITE requests; then compare with the backing file. */
static void t_large_random_io(void)
{
    enum { SIZE = 3 * 1024 * 1024 };
    unsigned char *want = calloc(SIZE, 1), *got = malloc(SIZE);
    int fd = open(M("big.bin"), O_RDWR | O_CREAT | O_TRUNC, 0600);
    CHECK(fd >= 0);
    srand(7);
    int ok = 1;
    for (int i = 0; i < 60 && ok; i++) {
        size_t off = (size_t)rand() % (SIZE - 1), len = 1 + (size_t)rand() % 400000;
        if (off + len > SIZE)
            len = SIZE - off;
        for (size_t j = 0; j < len; j++)
            want[off + j] = (unsigned char)rand();
        ok = pwrite(fd, want + off, len, (off_t)off) == (ssize_t)len;
    }
    CHECK(ok);
    CHECK(ftruncate(fd, SIZE) == 0);
    CHECK(pread(fd, got, SIZE, 0) == SIZE && memcmp(want, got, SIZE) == 0);
    close(fd);

    memset(got, 0, SIZE);
    fd = open(R("big.bin"), O_RDONLY);
    CHECK(fd >= 0 && read(fd, got, SIZE) == SIZE && memcmp(want, got, SIZE) == 0);
    close(fd);
    free(want);
    free(got);
}

static void t_append_and_truncate(void)
{
    CHECK(write_file(M("log.txt"), "one\n") == 0);
    int fd = open(M("log.txt"), O_WRONLY | O_APPEND);
    CHECK(fd >= 0 && write(fd, "two\n", 4) == 4);
    close(fd);
    CHECK(strcmp(read_file(M("log.txt")), "one\ntwo\n") == 0);

    CHECK(truncate(M("log.txt"), 3) == 0);
    CHECK(strcmp(read_file(R("log.txt")), "one") == 0);
    CHECK(truncate(M("log.txt"), 5) == 0);
    struct stat st;
    CHECK(stat(R("log.txt"), &st) == 0 && st.st_size == 5);
    /* O_TRUNC on open goes through OPEN with ATOMIC_O_TRUNC */
    fd = open(M("log.txt"), O_WRONLY | O_TRUNC);
    CHECK(fd >= 0);
    close(fd);
    CHECK(stat(R("log.txt"), &st) == 0 && st.st_size == 0);
}

static void t_directories(void)
{
    CHECK(mkdir(M("d1"), 0750) == 0);
    struct stat st;
    CHECK(stat(R("d1"), &st) == 0 && S_ISDIR(st.st_mode) && (st.st_mode & 0777) == 0750);
    CHECK(mkdir(M("d1/d2"), 0755) == 0);
    CHECK(write_file(M("d1/d2/f"), "deep") == 0);
    CHECK(strcmp(read_file(R("d1/d2/f")), "deep") == 0);
    CHECK(unlink(M("d1/d2/f")) == 0);
    CHECK(rmdir(M("d1/d2")) == 0);
    CHECK(stat(R("d1/d2"), &st) < 0 && errno == ENOENT);
}

/* Many entries force the kernel to call READDIR several times, resuming
 * from offsets; every name must come back exactly once. */
static void t_big_directory(void)
{
    enum { N = 600 };
    CHECK(mkdir(M("many"), 0755) == 0);
    int ok = 1;
    for (int i = 0; i < N && ok; i++) {
        int fd = open(M("many/entry-with-a-longish-name-%04d", i), O_CREAT | O_WRONLY, 0644);
        ok = fd >= 0;
        close(fd);
    }
    CHECK(ok);
    static char seen[N];
    memset(seen, 0, sizeof seen);
    DIR *d = opendir(M("many"));
    CHECK(d != NULL);
    int total = 0, dup = 0, partial = 0;
    struct dirent *e;
    while ((e = readdir(d))) {
        int i;
        if (sscanf(e->d_name, "entry-with-a-longish-name-%d", &i) == 1 && i >= 0 && i < N) {
            dup += seen[i]++;
            total++;
        }
        if (++partial == 50) /* rewind once mid-stream: offset handling */
            break;
    }
    rewinddir(d);
    memset(seen, 0, sizeof seen);
    total = 0;
    while ((e = readdir(d))) {
        int i;
        if (sscanf(e->d_name, "entry-with-a-longish-name-%d", &i) == 1 && i >= 0 && i < N) {
            dup += seen[i]++;
            total++;
        }
    }
    closedir(d);
    CHECK(total == N);
    CHECK(dup == 0);
}

static void t_rename(void)
{
    CHECK(write_file(M("r1"), "A") == 0);
    CHECK(rename(M("r1"), M("r2")) == 0);
    CHECK(access(R("r1"), F_OK) < 0 && strcmp(read_file(R("r2")), "A") == 0);

    CHECK(mkdir(M("rd"), 0755) == 0);
    CHECK(rename(M("r2"), M("rd/r3")) == 0); /* across directories */
    CHECK(strcmp(read_file(M("rd/r3")), "A") == 0);

    CHECK(write_file(M("victim"), "old") == 0);
    CHECK(rename(M("rd/r3"), M("victim")) == 0); /* replaces the target */
    CHECK(strcmp(read_file(R("victim")), "A") == 0);

    CHECK(write_file(M("other"), "B") == 0);
    errno = 0;
    CHECK(renameat2(AT_FDCWD, M("victim"), AT_FDCWD, M("other"), RENAME_NOREPLACE) < 0 &&
          errno == EEXIST);
    CHECK(renameat2(AT_FDCWD, M("victim"), AT_FDCWD, M("other"), RENAME_EXCHANGE) == 0);
    CHECK(strcmp(read_file(R("victim")), "B") == 0 && strcmp(read_file(R("other")), "A") == 0);
}

/* Nodes follow inodes, not paths: renaming a directory must not break
 * names the kernel already resolved beneath it, or open files. */
static void t_rename_keeps_nodes_valid(void)
{
    CHECK(mkdir(M("before"), 0755) == 0);
    CHECK(write_file(M("before/f"), "x") == 0);
    struct stat st1, st2;
    CHECK(stat(M("before/f"), &st1) == 0);
    int fd = open(M("before/f"), O_RDWR | O_APPEND);
    CHECK(fd >= 0);
    CHECK(rename(M("before"), M("after")) == 0);
    CHECK(write(fd, "y", 1) == 1);
    close(fd);
    CHECK(strcmp(read_file(M("after/f")), "xy") == 0);
    CHECK(stat(M("after/f"), &st2) == 0 && st1.st_ino == st2.st_ino);
    CHECK(write_file(M("after/g"), "new") == 0);
    CHECK(strcmp(read_file(R("after/g")), "new") == 0);
}

static void t_unlink_while_open(void)
{
    CHECK(write_file(M("ghost"), "boo") == 0);
    int fd = open(M("ghost"), O_RDWR);
    CHECK(fd >= 0);
    CHECK(unlink(M("ghost")) == 0);
    CHECK(access(R("ghost"), F_OK) < 0 && access(M("ghost"), F_OK) < 0);
    char buf[8] = { 0 };
    CHECK(pwrite(fd, "!", 1, 3) == 1);
    CHECK(pread(fd, buf, sizeof buf - 1, 0) == 4 && strcmp(buf, "boo!") == 0);
    struct stat st;
    CHECK(fstat(fd, &st) == 0 && st.st_nlink == 0);
    close(fd);
}

static void t_symlinks(void)
{
    CHECK(symlink("seed.txt", M("link")) == 0);
    char buf[PATH_MAX];
    ssize_t n = readlink(M("link"), buf, sizeof buf - 1);
    CHECK(n == 8 && memcmp(buf, "seed.txt", 8) == 0);
    n = readlink(R("link"), buf, sizeof buf - 1);
    CHECK(n == 8 && memcmp(buf, "seed.txt", 8) == 0);
    struct stat st;
    CHECK(lstat(M("link"), &st) == 0 && S_ISLNK(st.st_mode));
    CHECK(stat(M("link"), &st) == 0 && S_ISREG(st.st_mode)); /* the kernel follows it */
    CHECK(strcmp(read_file(M("link")), "seeded\n") == 0);
    CHECK(symlink("/nowhere/at/all", M("dangling")) == 0);
    errno = 0;
    CHECK(open(M("dangling"), O_RDONLY) < 0 && errno == ENOENT);
}

static void t_hard_links(void)
{
    CHECK(write_file(M("h1"), "same") == 0);
    CHECK(link(M("h1"), M("h2")) == 0);
    struct stat a, b;
    CHECK(stat(M("h1"), &a) == 0 && stat(M("h2"), &b) == 0);
    CHECK(a.st_ino == b.st_ino && b.st_nlink == 2);
    CHECK(write_file(M("h2"), "changed") == 0);
    CHECK(strcmp(read_file(M("h1")), "changed") == 0);
    CHECK(stat(R("h1"), &a) == 0 && stat(R("h2"), &b) == 0 && a.st_ino == b.st_ino);
    CHECK(unlink(M("h1")) == 0);
    CHECK(stat(M("h2"), &b) == 0 && b.st_nlink == 1);
}

static void t_chmod_chown_utimens(void)
{
    CHECK(write_file(M("meta"), "m") == 0);
    struct stat st;
    CHECK(chmod(M("meta"), 0604) == 0);
    CHECK(stat(R("meta"), &st) == 0 && (st.st_mode & 07777) == 0604);
    CHECK(chown(M("meta"), 1234, 5678) == 0);
    CHECK(stat(R("meta"), &st) == 0 && st.st_uid == 1234 && st.st_gid == 5678);
    CHECK(lchown(M("link"), 4321, 8765) == 0); /* the link itself, not seed.txt */
    CHECK(lstat(R("link"), &st) == 0 && st.st_uid == 4321);
    CHECK(stat(R("seed.txt"), &st) == 0 && st.st_uid == 0);

    struct timespec ts[2] = { { 1000000000, 123456789 }, { 1234567890, 987654321 } };
    CHECK(utimensat(AT_FDCWD, M("meta"), ts, 0) == 0);
    CHECK(stat(R("meta"), &st) == 0);
    CHECK(st.st_atim.tv_sec == 1000000000 && st.st_atim.tv_nsec == 123456789);
    CHECK(st.st_mtim.tv_sec == 1234567890 && st.st_mtim.tv_nsec == 987654321);
    CHECK(stat(M("meta"), &st) == 0 && st.st_mtim.tv_nsec == 987654321);

    struct timespec now[2] = { { 0, UTIME_OMIT }, { 0, UTIME_NOW } };
    time_t before = time(NULL);
    CHECK(utimensat(AT_FDCWD, M("meta"), now, 0) == 0);
    CHECK(stat(R("meta"), &st) == 0 && st.st_mtim.tv_sec >= before &&
          st.st_atim.tv_sec == 1000000000);
}

static void t_mknod_fifo(void)
{
    CHECK(mkfifo(M("pipe"), 0600) == 0);
    struct stat st;
    CHECK(stat(R("pipe"), &st) == 0 && S_ISFIFO(st.st_mode));
    CHECK(lstat(M("pipe"), &st) == 0 && S_ISFIFO(st.st_mode));
}

static void t_statfs(void)
{
    struct statvfs a, b;
    CHECK(statvfs(M(""), &a) == 0 && statvfs(root, &b) == 0);
    CHECK(a.f_blocks == b.f_blocks && a.f_bsize == b.f_bsize && a.f_namemax == b.f_namemax);
}

static void t_xattrs(void)
{
    CHECK(write_file(M("x"), "x") == 0);
    if (setxattr(R("x"), "user.probe", "1", 1, 0) < 0 && errno == ENOTSUP) {
        fprintf(stderr, "  (backing fs has no user xattrs; skipping xattr checks)\n");
        return;
    }
    removexattr(R("x"), "user.probe");
    CHECK(setxattr(M("x"), "user.color", "blue", 4, XATTR_CREATE) == 0);
    errno = 0;
    CHECK(setxattr(M("x"), "user.color", "red", 3, XATTR_CREATE) < 0 && errno == EEXIST);
    char buf[64];
    CHECK(getxattr(M("x"), "user.color", NULL, 0) == 4); /* size probe */
    CHECK(getxattr(M("x"), "user.color", buf, sizeof buf) == 4 && memcmp(buf, "blue", 4) == 0);
    CHECK(getxattr(R("x"), "user.color", buf, sizeof buf) == 4);
    errno = 0;
    CHECK(getxattr(M("x"), "user.color", buf, 2) < 0 && errno == ERANGE);
    ssize_t n = listxattr(M("x"), buf, sizeof buf);
    CHECK(n == 11 && strcmp(buf, "user.color") == 0);
    CHECK(removexattr(M("x"), "user.color") == 0);
    errno = 0;
    CHECK(getxattr(M("x"), "user.color", buf, sizeof buf) < 0 && errno == ENODATA);
}

static void t_copy_tree(void)
{
    char cmd[3 * PATH_MAX];
    snprintf(cmd, sizeof cmd, "cp -a /usr/include/linux %s && diff -r /usr/include/linux %s >/dev/null",
             M("tree"), M("tree"));
    CHECK(system(cmd) == 0);
    snprintf(cmd, sizeof cmd, "diff -r /usr/include/linux %s >/dev/null", R("tree"));
    CHECK(system(cmd) == 0);
    snprintf(cmd, sizeof cmd, "rm -r %s", M("tree"));
    CHECK(system(cmd) == 0);
    CHECK(access(R("tree"), F_OK) < 0);
}

/* Dropping the kernel's dentry and inode caches makes it FORGET every node
 * it no longer needs. Afterwards everything must still resolve, and when the
 * daemon exits only the root should remain in its node table. */
static void t_forget_after_cache_drop(void)
{
    sync();
    int fd = open("/proc/sys/vm/drop_caches", O_WRONLY);
    if (fd < 0) {
        fprintf(stderr, "  (cannot drop caches; skipping)\n");
        return;
    }
    CHECK(write(fd, "2", 1) == 1);
    close(fd);
    CHECK(log_contains("] FORGET node") || log_contains("] BATCH_FORGET node"));
    CHECK(strcmp(read_file(M("after/f")), "xy") == 0);
    struct stat a, b;
    CHECK(stat(M("h2"), &a) == 0 && stat(R("h2"), &b) == 0 && a.st_ino == b.st_ino);
}

static void t_log_written(void)
{
    CHECK(log_contains("INIT node 0"));
    CHECK(log_contains("LOOKUP / (uid 0"));
    CHECK(log_contains("name=\"new.txt\" mode=0644"));
    CHECK(log_contains("] WRITE /new.txt"));
    CHECK(log_contains("] READLINK /link"));
    /* paths in the log follow renames */
    CHECK(log_contains("] GETATTR /after/f"));
}

/* ---- driver ----------------------------------------------------------------- */

#define RUN(fn)                    \
    do {                           \
        current = #fn;             \
        int before = failures;     \
        fn();                      \
        printf("%s %s\n", failures == before ? "ok  " : "FAIL", #fn + 2); \
    } while (0)

int main(int argc, char **argv)
{
    if (argc != 2) {
        fprintf(stderr, "usage: test_mount path/to/bbfs\n");
        return 2;
    }
    bbfs_bin = argv[1];
    setvbuf(stdout, NULL, _IOLBF, 0);
    if (geteuid() != 0 || access("/dev/fuse", R_OK | W_OK) < 0) {
        printf("test_mount: skipped (needs root and /dev/fuse)\n");
        return 77;
    }
    snprintf(base, sizeof base, "/tmp/bbfs-test-XXXXXX");
    if (!mkdtemp(base)) {
        perror("mkdtemp");
        return 1;
    }
    snprintf(root, sizeof root, "%s/root", base);
    snprintf(mnt, sizeof mnt, "%s/mnt", base);
    snprintf(logpath, sizeof logpath, "%s/bbfs.log", base);
    mkdir(root, 0755);
    mkdir(mnt, 0755);
    write_file(R("seed.txt"), "seeded\n");
    mkdir(R("seeddir"), 0755);
    write_file(R("seeddir/inner.txt"), "inner\n");

    pid_t pid = start_daemon("1");
    if (pid < 0) {
        fprintf(stderr, "could not mount bbfs\n");
        return 1;
    }
    RUN(t_listing_matches_backing);
    RUN(t_read_seeded_file);
    RUN(t_create_write_lands_in_backing);
    RUN(t_errors);
    RUN(t_large_random_io);
    RUN(t_append_and_truncate);
    RUN(t_directories);
    RUN(t_big_directory);
    RUN(t_rename);
    RUN(t_rename_keeps_nodes_valid);
    RUN(t_unlink_while_open);
    RUN(t_symlinks);
    RUN(t_hard_links);
    RUN(t_chmod_chown_utimens);
    RUN(t_mknod_fifo);
    RUN(t_statfs);
    RUN(t_xattrs);
    RUN(t_copy_tree);
    RUN(t_forget_after_cache_drop);
    RUN(t_log_written);

    current = "sigterm_unmounts";
    CHECK(kill(pid, SIGTERM) == 0);
    CHECK(wait_daemon(pid) == 0);
    CHECK(!is_mounted());
    /* After the cache drop, only the root (and anything the last few tests
     * looked up again) should still be referenced, not hundreds of nodes. */
    {
        FILE *f = fopen(logpath, "r");
        char line[1024];
        unsigned long left = (unsigned long)-1;
        while (f && fgets(line, sizeof line, f)) {
            char *p = strstr(line, "exiting; ");
            if (p)
                sscanf(p, "exiting; %lu", &left);
        }
        if (f)
            fclose(f);
        CHECK(left >= 1 && left < 50);
    }
    printf("%s sigterm_unmounts\n", failures ? "?   " : "ok  ");

    /* Second daemon, no caching: the backing dir is changed behind its
     * back and the mount must see it; then an external umount must make
     * the daemon exit cleanly. */
    current = "uncached_and_external_umount";
    int before = failures;
    pid = start_daemon("0");
    CHECK(pid > 0);
    if (pid > 0) {
        CHECK(strcmp(read_file(M("seed.txt")), "seeded\n") == 0);
        CHECK(write_file(R("seed.txt"), "changed behind its back\n") == 0);
        CHECK(strcmp(read_file(M("seed.txt")), "changed behind its back\n") == 0);
        CHECK(umount(mnt) == 0);
        CHECK(wait_daemon(pid) == 0);
        CHECK(log_contains("filesystem was unmounted"));
    }
    printf("%s uncached_and_external_umount\n", failures == before ? "ok  " : "FAIL");

    if (is_mounted())
        umount2(mnt, MNT_DETACH);
    if (!failures) {
        char cmd[PATH_MAX + 16];
        snprintf(cmd, sizeof cmd, "rm -rf %s", base);
        if (system(cmd) != 0)
            fprintf(stderr, "could not remove %s\n", base);
    } else {
        fprintf(stderr, "left %s for inspection\n", base);
    }
    printf("test_mount: %d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
