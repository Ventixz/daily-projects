/* fs_test.c - ordinary system calls against a live bbfs mount, checked
 * against the real directory underneath.
 *
 * usage: fs_test MOUNTPOINT ROOTDIR
 * The mount must use -o allow_other so the permission tests can run as
 * another user. Needs root. */
#define _GNU_SOURCE
#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/wait.h>
#include <sys/xattr.h>
#include <time.h>
#include <unistd.h>

static int failures, checks;
static const char *current;
static const char *M, *R; /* mount, root */

#define CHECK(cond)                                                                 \
    do {                                                                            \
        checks++;                                                                   \
        if (!(cond)) {                                                              \
            failures++;                                                             \
            fprintf(stderr, "FAIL %s: line %d: %s (errno %d: %s)\n", current, __LINE__, \
                    #cond, errno, strerror(errno));                                 \
        }                                                                           \
    } while (0)

static char *mp(const char *rel) { /* path in the mount */
    static char buf[4][1024];
    static int i;
    i = (i + 1) % 4;
    snprintf(buf[i], sizeof buf[i], "%s/%s", M, rel);
    return buf[i];
}

static char *rp(const char *rel) { /* path in the root */
    static char buf[4][1024];
    static int i;
    i = (i + 1) % 4;
    snprintf(buf[i], sizeof buf[i], "%s/%s", R, rel);
    return buf[i];
}

static int put(const char *path, const char *s) {
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0)
        return -1;
    ssize_t n = write(fd, s, strlen(s));
    close(fd);
    return n == (ssize_t)strlen(s) ? 0 : -1;
}

/* Read a whole small file into a static buffer, or NULL. */
static const char *get(const char *path) {
    static char buf[4096];
    int fd = open(path, O_RDONLY);
    if (fd < 0)
        return NULL;
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    if (n < 0)
        return NULL;
    buf[n] = '\0';
    return buf;
}

static void test_basic_io(void) {
    current = "write and read";
    CHECK(put(mp("hello.txt"), "hello through fuse\n") == 0);
    const char *s = get(rp("hello.txt"));
    CHECK(s && strcmp(s, "hello through fuse\n") == 0);
    CHECK(put(rp("behind.txt"), "written underneath\n") == 0);
    s = get(mp("behind.txt"));
    CHECK(s && strcmp(s, "written underneath\n") == 0);
}

static void test_large_file(void) {
    current = "5 MiB in odd-sized writes";
    enum { SIZE = 5 * 1024 * 1024 + 123 };
    unsigned char *data = malloc(SIZE), *back = malloc(SIZE);
    unsigned x = 12345;
    for (size_t i = 0; i < SIZE; i++)
        data[i] = (unsigned char)((x = x * 1103515245 + 12345) >> 16);
    int fd = open(mp("big.bin"), O_WRONLY | O_CREAT | O_TRUNC, 0644);
    CHECK(fd >= 0);
    size_t done = 0, chunk = 1;
    while (done < SIZE) {
        size_t n = chunk < SIZE - done ? chunk : SIZE - done;
        ssize_t w = write(fd, data + done, n);
        if (w <= 0)
            break;
        done += (size_t)w;
        chunk = chunk * 3 + 7; /* 1, 10, 37, ... up past the 128 KiB request size */
        if (chunk > 1000000)
            chunk = 4093;
    }
    CHECK(done == SIZE);
    close(fd);
    struct stat st;
    CHECK(stat(rp("big.bin"), &st) == 0 && st.st_size == SIZE);
    fd = open(rp("big.bin"), O_RDONLY);
    CHECK(read(fd, back, SIZE) == SIZE && memcmp(data, back, SIZE) == 0);
    close(fd);
    /* And read back through the mount in one big read. */
    memset(back, 0, SIZE);
    fd = open(mp("big.bin"), O_RDONLY);
    size_t got = 0;
    ssize_t n;
    while ((n = read(fd, back + got, SIZE - got)) > 0)
        got += (size_t)n;
    close(fd);
    CHECK(got == SIZE && memcmp(data, back, SIZE) == 0);
    free(data);
    free(back);
}

static void test_offsets(void) {
    current = "holes, append, truncate";
    int fd = open(mp("sparse"), O_RDWR | O_CREAT | O_TRUNC, 0644);
    CHECK(pwrite(fd, "end", 3, 1 << 20) == 3);
    char buf[8] = "xxxxxxx";
    CHECK(pread(fd, buf, 4, 1000) == 4 && memcmp(buf, "\0\0\0\0", 4) == 0);
    struct stat st;
    CHECK(fstat(fd, &st) == 0 && st.st_size == (1 << 20) + 3);
    close(fd);

    put(mp("log.txt"), "one\n");
    fd = open(mp("log.txt"), O_WRONLY | O_APPEND);
    CHECK(write(fd, "two\n", 4) == 4);
    close(fd);
    const char *s = get(rp("log.txt"));
    CHECK(s && strcmp(s, "one\ntwo\n") == 0);

    fd = open(mp("log.txt"), O_WRONLY | O_TRUNC);
    CHECK(fd >= 0);
    close(fd);
    CHECK(stat(rp("log.txt"), &st) == 0 && st.st_size == 0);

    put(mp("cut.txt"), "0123456789");
    CHECK(truncate(mp("cut.txt"), 4) == 0);
    s = get(rp("cut.txt"));
    CHECK(s && strcmp(s, "0123") == 0);
}

static void test_unlink_open(void) {
    current = "unlink while open";
    put(mp("doomed.txt"), "still here");
    int fd = open(mp("doomed.txt"), O_RDWR);
    CHECK(unlink(mp("doomed.txt")) == 0);
    CHECK(access(mp("doomed.txt"), F_OK) < 0 && errno == ENOENT);
    CHECK(access(rp("doomed.txt"), F_OK) < 0 && errno == ENOENT);
    char buf[32] = {0};
    CHECK(pread(fd, buf, sizeof buf - 1, 0) == 10 && strcmp(buf, "still here") == 0);
    CHECK(pwrite(fd, "STILL", 5, 0) == 5);
    struct stat st;
    CHECK(fstat(fd, &st) == 0 && st.st_nlink == 0);
    close(fd);
}

static void test_rename(void) {
    current = "rename";
    CHECK(mkdir(mp("a"), 0755) == 0 && mkdir(mp("b"), 0755) == 0);
    put(mp("a/f"), "f");
    put(mp("b/g"), "g");
    CHECK(rename(mp("a/f"), mp("b/f2")) == 0);
    CHECK(access(rp("b/f2"), F_OK) == 0 && access(rp("a/f"), F_OK) < 0);
    CHECK(rename(mp("b/f2"), mp("b/g")) == 0); /* replaces */
    const char *s = get(mp("b/g"));
    CHECK(s && strcmp(s, "f") == 0);
    put(mp("b/h"), "h");
    CHECK(renameat2(AT_FDCWD, mp("b/h"), AT_FDCWD, mp("b/g"), RENAME_NOREPLACE) < 0 && errno == EEXIST);
    CHECK(renameat2(AT_FDCWD, mp("b/h"), AT_FDCWD, mp("b/g"), RENAME_EXCHANGE) == 0);
    s = get(rp("b/g"));
    CHECK(s && strcmp(s, "h") == 0);
    s = get(rp("b/h"));
    CHECK(s && strcmp(s, "f") == 0);
    /* Rename a directory that has children the kernel already knows about. */
    put(mp("a/inner"), "deep");
    CHECK(stat(mp("a/inner"), &(struct stat){0}) == 0);
    CHECK(rename(mp("a"), mp("b/a-moved")) == 0);
    s = get(mp("b/a-moved/inner"));
    CHECK(s && strcmp(s, "deep") == 0);
}

static void test_behind_the_back(void) {
    current = "changes made in the root directly";
    /* An open file follows its inode, not its name. */
    put(mp("wander.txt"), "v1");
    int fd = open(mp("wander.txt"), O_RDWR);
    CHECK(rename(rp("wander.txt"), rp("wandered.txt")) == 0);
    CHECK(pwrite(fd, "v2", 2, 0) == 2);
    close(fd);
    const char *s = get(rp("wandered.txt"));
    CHECK(s && strcmp(s, "v2") == 0);
    /* With -t 0 the kernel caches nothing, so the new name shows up at once
     * and the old one is gone. */
    CHECK(access(mp("wandered.txt"), F_OK) == 0);
    CHECK(access(mp("wander.txt"), F_OK) < 0 && errno == ENOENT);
    CHECK(mkdir(rp("made-below"), 0700) == 0);
    struct stat st;
    CHECK(stat(mp("made-below"), &st) == 0 && S_ISDIR(st.st_mode) && (st.st_mode & 0777) == 0700);
}

static void test_links(void) {
    current = "hard and symbolic links";
    put(mp("orig"), "shared");
    CHECK(link(mp("orig"), mp("alias")) == 0);
    struct stat a, b, under;
    CHECK(stat(mp("orig"), &a) == 0 && stat(mp("alias"), &b) == 0 && stat(rp("orig"), &under) == 0);
    CHECK(a.st_ino == b.st_ino && a.st_ino == under.st_ino);
    CHECK(a.st_nlink == 2);
    put(mp("alias"), "changed");
    const char *s = get(mp("orig"));
    CHECK(s && strcmp(s, "changed") == 0);

    CHECK(symlink("orig", mp("sym")) == 0);
    char buf[64] = {0};
    CHECK(readlink(mp("sym"), buf, sizeof buf) == 4 && strcmp(buf, "orig") == 0);
    CHECK(readlink(rp("sym"), buf, sizeof buf) == 4);
    CHECK(lstat(mp("sym"), &a) == 0 && S_ISLNK(a.st_mode));
    CHECK(stat(mp("sym"), &a) == 0 && S_ISREG(a.st_mode) && a.st_ino == b.st_ino);
    s = get(mp("sym"));
    CHECK(s && strcmp(s, "changed") == 0);
    /* Dangling, and a target with slashes. */
    CHECK(symlink("no/such/thing", mp("dangle")) == 0);
    CHECK(stat(mp("dangle"), &a) < 0 && errno == ENOENT);
    CHECK(lstat(mp("dangle"), &a) == 0 && a.st_size == 13);
    /* Times on the link itself, not its target. */
    struct timespec ts[2] = {{1000, 0}, {2000, 0}};
    CHECK(utimensat(AT_FDCWD, mp("sym"), ts, AT_SYMLINK_NOFOLLOW) == 0);
    CHECK(lstat(rp("sym"), &a) == 0 && a.st_mtime == 2000);
    CHECK(stat(rp("orig"), &b) == 0 && b.st_mtime != 2000);
}

static void test_dirs(void) {
    current = "directories";
    CHECK(mkdir(mp("d"), 0750) == 0);
    struct stat st;
    CHECK(stat(rp("d"), &st) == 0 && (st.st_mode & 0777) == 0750);
    CHECK(mkdir(mp("d"), 0750) < 0 && errno == EEXIST);
    put(mp("d/x"), "");
    CHECK(rmdir(mp("d")) < 0 && errno == ENOTEMPTY);
    CHECK(unlink(mp("d/x")) == 0 && rmdir(mp("d")) == 0);
    CHECK(access(rp("d"), F_OK) < 0);
    CHECK(rmdir(mp("hello.txt")) < 0 && errno == ENOTDIR);
    CHECK(unlink(mp("b")) < 0 && (errno == EISDIR || errno == EPERM));

    /* 1000 entries: the listing through the mount matches the real one. */
    CHECK(mkdir(mp("crowd"), 0755) == 0);
    for (int i = 0; i < 1000; i++) {
        char name[64];
        snprintf(name, sizeof name, "crowd/entry-%04d-with-padding-to-make-it-long", i);
        int fd = open(mp(name), O_CREAT | O_WRONLY, 0644);
        close(fd);
    }
    DIR *d = opendir(mp("crowd"));
    int count = 0, bad = 0;
    static char seen[1000];
    struct dirent *e;
    while ((e = readdir(d))) {
        int i;
        if (e->d_name[0] == '.')
            continue;
        if (sscanf(e->d_name, "entry-%d", &i) != 1 || i < 0 || i >= 1000 || seen[i]++)
            bad++;
        count++;
    }
    /* rewinddir + read again: the second pass must match too */
    rewinddir(d);
    int again = 0;
    while ((e = readdir(d)))
        again += e->d_name[0] != '.';
    closedir(d);
    CHECK(count == 1000 && bad == 0 && again == 1000);
}

static void test_metadata(void) {
    current = "chmod, chown, utimens, statfs, mknod";
    put(mp("meta"), "m");
    CHECK(chmod(mp("meta"), 0604) == 0);
    struct stat st;
    CHECK(stat(rp("meta"), &st) == 0 && (st.st_mode & 07777) == 0604);
    CHECK(chown(mp("meta"), 1234, 5678) == 0);
    CHECK(stat(rp("meta"), &st) == 0 && st.st_uid == 1234 && st.st_gid == 5678);
    struct timespec ts[2] = {{1111111111, 500}, {1222222222, 600}};
    CHECK(utimensat(AT_FDCWD, mp("meta"), ts, 0) == 0);
    CHECK(stat(rp("meta"), &st) == 0 && st.st_atime == 1111111111 && st.st_mtime == 1222222222);
    CHECK(st.st_mtim.tv_nsec == 600);
    CHECK(utimensat(AT_FDCWD, mp("meta"), NULL, 0) == 0); /* "now" */
    CHECK(stat(rp("meta"), &st) == 0 && st.st_mtime > time(NULL) - 60);

    struct statvfs a, b;
    CHECK(statvfs(M, &a) == 0 && statvfs(R, &b) == 0);
    CHECK(a.f_blocks == b.f_blocks && a.f_bsize == b.f_bsize);

    CHECK(mkfifo(mp("pipe"), 0600) == 0);
    CHECK(stat(rp("pipe"), &st) == 0 && S_ISFIFO(st.st_mode));
}

static void test_umask(void) {
    current = "umask applied once";
    mode_t old = umask(022);
    put(mp("um1"), "");
    umask(077);
    put(mp("um2"), "");
    CHECK(mkdir(mp("umd"), 0777) == 0);
    /* 002 is the case that catches a daemon whose own umask (often 022)
     * gets applied on top of the caller's. */
    umask(002);
    close(open(mp("um3"), O_CREAT | O_WRONLY, 0666));
    CHECK(mkdir(mp("umd2"), 0777) == 0);
    umask(old);
    struct stat st;
    CHECK(stat(rp("um1"), &st) == 0 && (st.st_mode & 0777) == 0644);
    CHECK(stat(rp("um2"), &st) == 0 && (st.st_mode & 0777) == 0600);
    CHECK(stat(rp("umd"), &st) == 0 && (st.st_mode & 0777) == 0700);
    CHECK(stat(rp("um3"), &st) == 0 && (st.st_mode & 0777) == 0664);
    CHECK(stat(rp("umd2"), &st) == 0 && (st.st_mode & 0777) == 0775);
}

static void test_xattr(void) {
    current = "extended attributes";
    put(mp("xa"), "");
    CHECK(setxattr(mp("xa"), "user.colour", "blue", 4, 0) == 0);
    char buf[64] = {0};
    CHECK(getxattr(rp("xa"), "user.colour", buf, sizeof buf) == 4 && memcmp(buf, "blue", 4) == 0);
    memset(buf, 0, sizeof buf);
    CHECK(getxattr(mp("xa"), "user.colour", NULL, 0) == 4);
    CHECK(getxattr(mp("xa"), "user.colour", buf, sizeof buf) == 4 && memcmp(buf, "blue", 4) == 0);
    CHECK(getxattr(mp("xa"), "user.colour", buf, 2) < 0 && errno == ERANGE);
    CHECK(setxattr(mp("xa"), "user.colour", "red", 3, XATTR_CREATE) < 0 && errno == EEXIST);
    ssize_t n = listxattr(mp("xa"), buf, sizeof buf);
    CHECK(n > 0 && memmem(buf, (size_t)n, "user.colour", 12) != NULL);
    CHECK(removexattr(mp("xa"), "user.colour") == 0);
    CHECK(getxattr(rp("xa"), "user.colour", buf, sizeof buf) < 0 && errno == ENODATA);
}

static void test_mmap_fsync(void) {
    current = "mmap and fsync";
    put(mp("mapped"), "page cache path");
    int fd = open(mp("mapped"), O_RDONLY);
    char *p = mmap(NULL, 15, PROT_READ, MAP_PRIVATE, fd, 0);
    CHECK(p != MAP_FAILED && memcmp(p, "page cache path", 15) == 0);
    if (p != MAP_FAILED)
        munmap(p, 15);
    close(fd);
    fd = open(mp("mapped"), O_WRONLY);
    CHECK(write(fd, "PAGE", 4) == 4);
    CHECK(fsync(fd) == 0 && fdatasync(fd) == 0);
    close(fd);
    int dfd = open(M, O_RDONLY | O_DIRECTORY);
    CHECK(fsync(dfd) == 0);
    close(dfd);
}

static void test_permissions(void) {
    current = "permissions as another user";
    put(mp("secret"), "root only");
    chmod(mp("secret"), 0600);
    put(mp("public"), "anyone");
    chmod(mp("public"), 0644);
    CHECK(mkdir(mp("drop"), 01777) == 0);
    chmod(mp("drop"), 01777);

    pid_t pid = fork();
    if (pid == 0) {
        if (setgid(65534) < 0 || setuid(65534) < 0)
            _exit(10);
        if (open(mp("secret"), O_RDONLY) >= 0 || errno != EACCES)
            _exit(11);
        if (!get(mp("public")))
            _exit(12);
        if (open(mp("public"), O_WRONLY) >= 0 || errno != EACCES)
            _exit(13);
        if (put(mp("drop/mine"), "x") < 0)
            _exit(14);
        if (unlink(mp("hello.txt")) == 0 || errno != EACCES)
            _exit(15);
        _exit(0);
    }
    int status;
    waitpid(pid, &status, 0);
    CHECK(WIFEXITED(status) && WEXITSTATUS(status) == 0);
    if (WIFEXITED(status) && WEXITSTATUS(status))
        fprintf(stderr, "  child step %d failed\n", WEXITSTATUS(status));
    /* The daemon runs as root, but the file belongs to whoever created it. */
    struct stat st;
    CHECK(stat(rp("drop/mine"), &st) == 0 && st.st_uid == 65534 && st.st_gid == 65534);
}

static void test_parallel(void) {
    current = "four writers at once";
    pid_t kids[4];
    for (int k = 0; k < 4; k++) {
        kids[k] = fork();
        if (kids[k] == 0) {
            char name[32], line[64];
            snprintf(name, sizeof name, "par-%d", k);
            int fd = open(mp(name), O_WRONLY | O_CREAT | O_TRUNC, 0644);
            for (int i = 0; i < 2000; i++) {
                int n = snprintf(line, sizeof line, "writer %d line %d\n", k, i);
                if (write(fd, line, (size_t)n) != n)
                    _exit(1);
            }
            close(fd);
            _exit(0);
        }
    }
    int ok = 1;
    for (int k = 0; k < 4; k++) {
        int status;
        waitpid(kids[k], &status, 0);
        ok &= WIFEXITED(status) && WEXITSTATUS(status) == 0;
    }
    CHECK(ok);
    for (int k = 0; k < 4; k++) {
        char name[32], expect[64];
        snprintf(name, sizeof name, "par-%d", k);
        FILE *f = fopen(rp(name), "r");
        char line[64];
        int i = 0, good = 1;
        while (f && fgets(line, sizeof line, f)) {
            snprintf(expect, sizeof expect, "writer %d line %d\n", k, i++);
            good &= strcmp(line, expect) == 0;
        }
        if (f)
            fclose(f);
        CHECK(good && i == 2000);
    }
}

int main(int argc, char **argv) {
    if (argc != 3) {
        fprintf(stderr, "usage: fs_test MOUNTPOINT ROOTDIR\n");
        return 2;
    }
    M = argv[1];
    R = argv[2];
    test_basic_io();
    test_large_file();
    test_offsets();
    test_unlink_open();
    test_rename();
    test_behind_the_back();
    test_links();
    test_dirs();
    test_metadata();
    test_umask();
    test_xattr();
    test_mmap_fsync();
    test_permissions();
    test_parallel();
    printf("fs_test: %d checks, %d failed\n", checks, failures);
    return failures ? 1 : 0;
}
