/* Unit tests that call bbfs's code directly, without mounting anything.
 *
 * The interesting part is confinement. Through a real mount the kernel
 * resolves every symlink itself, so a path containing one only reaches us if
 * the backing tree changes between the kernel's lookup and our syscall.
 * Calling the operations directly lets us hand them such paths on purpose. */
#define _GNU_SOURCE
#include "check.h"
#include "log.h"
#include "ops.h"

#include <fcntl.h>
#include <limits.h>
#include <stdlib.h>
#include <sys/stat.h>
#include <unistd.h>

static char base[256];

static char *pathf(const char *rel)
{
    static char bufs[4][PATH_MAX];
    static int i;
    char *b = bufs[i++ % 4];
    snprintf(b, PATH_MAX, "%s/%s", base, rel);
    return b;
}

static void write_file(const char *path, const char *text)
{
    int fd = open(path, O_WRONLY | O_CREAT | O_TRUNC, 0644);
    if (fd < 0 || write(fd, text, strlen(text)) < 0) {
        perror(path);
        exit(2);
    }
    close(fd);
}

static void test_escape(void)
{
    char out[128];
    log_escape(out, sizeof out, "plain/path.txt", 14);
    CHECK(strcmp(out, "plain/path.txt") == 0);

    log_escape(out, sizeof out, "a\nb\"c\\d\te", 9);
    CHECK(strcmp(out, "a\\nb\\\"c\\\\d\\te") == 0);

    const char raw[] = { 'x', 0x1b, '[', '2', 'J', (char)0xc3, (char)0xa9 };
    log_escape(out, sizeof out, raw, sizeof raw);
    CHECK(strcmp(out, "x\\x1b[2J\\xc3\\xa9") == 0);

    /* Never writes past the buffer and never splits an escape sequence. */
    char small[5];
    size_t n = log_escape(small, sizeof small, "ab\ncd", 5);
    CHECK(n == 4 && strcmp(small, "ab\\n") == 0);
    char tiny[4];
    n = log_escape(tiny, sizeof tiny, "ab\ncd", 5);
    CHECK(n == 2 && strcmp(tiny, "ab") == 0);

    CHECK(strcmp(q(NULL), "NULL") == 0);
    CHECK(strcmp(q("x\ny"), "\"x\\ny\"") == 0);
    CHECK(strcmp(qn("a\0b", 3), "\"a\\x00b\"") == 0);
}

static void test_log_lines(void)
{
    char logpath[PATH_MAX + 16];
    snprintf(logpath, sizeof logpath, "%s/unit.log", base);
    CHECK(log_open(logpath) == 0);
    log_call(0, "mkdir(%s, 0%o)", q("/evil\nfake = 0"), 0755u);
    log_call(-ENOENT, "getattr(%s)", q("/missing"));
    log_call(4096, "read(%s)", q("/f"));
    log_close();

    FILE *f = fopen(logpath, "r");
    CHECK(f != NULL);
    if (!f)
        return;
    char line[512];
    int lines = 0;
    while (fgets(line, sizeof line, f)) {
        lines++;
        CHECK(strncmp(line, "20", 2) == 0 && line[10] == 'T');
        CHECK(strstr(line, " [internal] ") != NULL);
        if (lines == 1)
            CHECK(strstr(line, "mkdir(\"/evil\\nfake = 0\", 0755) = 0\n") != NULL);
        if (lines == 2)
            CHECK(strstr(line, "getattr(\"/missing\") = -ENOENT\n") != NULL);
        if (lines == 3)
            CHECK(strstr(line, "read(\"/f\") = 4096\n") != NULL);
    }
    fclose(f);
    CHECK_EQ(lines, 3);   /* the newline in the name did not start a new line */
}

static void test_loc_split(void)
{
    struct bb_loc l;
    CHECK(bb_loc_get("/", &l) == 0 && strcmp(l.name, ".") == 0 && !l.owned);
    bb_loc_put(&l);
    CHECK(bb_loc_get("/top", &l) == 0 && strcmp(l.name, "top") == 0 && !l.owned);
    bb_loc_put(&l);
    CHECK(bb_loc_get("/root/sub/file", &l) == -ENOENT);   /* no such parent */
    CHECK(bb_loc_get("relative", &l) == -EINVAL);
    CHECK(bb_loc_get(NULL, &l) == -EINVAL);
    CHECK(bb_loc_get("/sub/..", &l) == -EINVAL);

    char longname[300];
    memset(longname, 'n', sizeof longname);
    longname[0] = '/';
    longname[sizeof longname - 1] = '\0';
    CHECK(bb_loc_get(longname, &l) == -ENAMETOOLONG);
}

/* Backing tree for the confinement tests:
 *   base/outside/secret          a file that must never be reachable
 *   base/root/sub/inner          an ordinary file
 *   base/root/escape -> ../outside
 *   base/root/abs    -> <base>/outside
 *   base/root/sublink -> sub      (harmless, but still a symlink) */
static void test_confinement(void)
{
    struct stat st;
    char buf[64];

    CHECK(bb_ops.getattr("/sub/inner", &st, NULL) == 0 && S_ISREG(st.st_mode));

    /* The symlinks themselves are visible and readable as links. */
    CHECK(bb_ops.getattr("/escape", &st, NULL) == 0 && S_ISLNK(st.st_mode));
    CHECK(bb_ops.readlink("/escape", buf, sizeof buf) == 0 && strcmp(buf, "../outside") == 0);

    /* A symlink in a parent position is refused instead of followed. */
    CHECK(bb_ops.getattr("/escape/secret", &st, NULL) == -ELOOP);
    CHECK(bb_ops.getattr("/abs/secret", &st, NULL) == -ELOOP);
    CHECK(bb_ops.getattr("/sublink/inner", &st, NULL) == -ELOOP);
    CHECK(bb_ops.unlink("/escape/secret") == -ELOOP);
    CHECK(bb_ops.truncate("/abs/secret", 0, NULL) == -ELOOP);
    CHECK(bb_ops.chmod("/escape/secret", 0777, NULL) == -ELOOP);

    /* ".." can't climb out either (FUSE never sends it, but be sure). */
    CHECK(bb_ops.getattr("/../outside/secret", &st, NULL) == -EXDEV);
    CHECK(bb_ops.getattr("/sub/../../outside/secret", &st, NULL) == -EXDEV);

    /* A symlink as the final component isn't followed by open/truncate. */
    struct fuse_file_info fi = { .flags = O_RDWR };
    CHECK(bb_ops.open("/escape", &fi) == -ELOOP);
    CHECK(symlinkat("../outside/secret", bb_state.rootfd, "fileln") == 0);
    CHECK(bb_ops.truncate("/fileln", 0, NULL) == -ELOOP);
    fi.flags = O_WRONLY | O_TRUNC;
    CHECK(bb_ops.create("/fileln", 0644, &fi) == -ELOOP);
    CHECK(bb_ops.utimens("/fileln", NULL, NULL) == 0);   /* touches the link itself */

    /* The secret is untouched after all that. */
    CHECK(stat(pathf("outside/secret"), &st) == 0 && st.st_size == 6 &&
          (st.st_mode & 07777) == 0600);

    /* Renames and links can't target paths through a symlink either. */
    CHECK(bb_ops.rename("/sub/inner", "/escape/stolen", 0) == -ELOOP);
    CHECK(bb_ops.link("/escape/secret", "/stolen") == -ELOOP);
    CHECK(access(pathf("outside/stolen"), F_OK) == -1);
}

/* Drive a file's whole life through the operations table. */
static void test_ops_direct(void)
{
    struct fuse_file_info fi = { .flags = O_RDWR };
    char buf[32];
    struct stat st;

    CHECK(bb_ops.mkdir("/d", 0750) == 0);
    CHECK(bb_ops.create("/d/f", 0640, &fi) == 0);
    CHECK(bb_ops.write("/d/f", "hello world", 11, 0, &fi) == 11);
    CHECK(bb_ops.read(NULL, buf, sizeof buf, 6, &fi) == 5 && memcmp(buf, "world", 5) == 0);
    CHECK(bb_ops.getattr(NULL, &st, &fi) == 0 && st.st_size == 11);
    CHECK(bb_ops.truncate(NULL, 5, &fi) == 0);
    CHECK(bb_ops.flush(NULL, &fi) == 0);
    CHECK(bb_ops.release(NULL, &fi) == 0);

    CHECK(stat(pathf("root/d/f"), &st) == 0 && st.st_size == 5 && (st.st_mode & 0777) == 0640);
    CHECK(bb_ops.rename("/d/f", "/d/g", 0) == 0);
    CHECK(bb_ops.rmdir("/d") == -ENOTEMPTY);
    CHECK(bb_ops.unlink("/d/g") == 0);
    CHECK(bb_ops.rmdir("/d") == 0);
    CHECK(bb_ops.getattr("/d", &st, NULL) == -ENOENT);
}

int main(void)
{
    snprintf(base, sizeof base, "/tmp/bbfs-unit-XXXXXX");
    if (!mkdtemp(base)) {
        perror("mkdtemp");
        return 2;
    }
    umask(022);
    mkdir(pathf("outside"), 0755);
    write_file(pathf("outside/secret"), "secret");
    chmod(pathf("outside/secret"), 0600);
    mkdir(pathf("root"), 0755);
    mkdir(pathf("root/sub"), 0755);
    write_file(pathf("root/sub/inner"), "inner");
    if (symlink("../outside", pathf("root/escape")) || symlink(pathf("outside"), pathf("root/abs")) ||
        symlink("sub", pathf("root/sublink"))) {
        perror("symlink");
        return 2;
    }

    bb_state.rootfd = open(pathf("root"), O_PATH | O_DIRECTORY | O_CLOEXEC);
    bb_state.euid = geteuid();
    if (bb_state.rootfd < 0) {
        perror("open root");
        return 2;
    }

    RUN(test_escape);
    RUN(test_log_lines);
    RUN(test_loc_split);
    RUN(test_confinement);
    RUN(test_ops_direct);

    char cmd[PATH_MAX + 16];
    snprintf(cmd, sizeof cmd, "rm -rf '%s'", base);
    if (system(cmd) != 0)
        fprintf(stderr, "could not remove %s\n", base);
    return checks_report();
}
