#define _GNU_SOURCE
#include "ops.h"
#include "log.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <inttypes.h>
#include <limits.h>
#include <linux/openat2.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/syscall.h>
#include <sys/xattr.h>
#include <unistd.h>

struct bb_state bb_state = { .rootfd = -1 };

/* Turns a syscall's -1/errno result into the -errno FUSE expects. A function,
 * not a macro: a macro would evaluate (and so run) the syscall twice. */
static inline int neg(int r)
{
    return r < 0 ? -errno : r;
}
#define NEG(r) neg(r)

/* An open file. The path is the one it was opened under, kept for the log:
 * with nullpath_ok, read/write/flush/release etc. get path == NULL. The log
 * prints it with a leading '@' to mark "path at open time": after a rename or
 * unlink it may no longer be the file's name. */
struct bb_file {
    int fd;
    char path[];
};

static struct bb_file *file_new(int fd, const char *path)
{
    size_t n = strlen(path) + 1;
    struct bb_file *f = malloc(sizeof *f + n);
    if (f) {
        f->fd = fd;
        memcpy(f->path, path, n);
    }
    return f;
}

#define BBF(fi) ((struct bb_file *)(uintptr_t)(fi)->fh)
#define FH(fi) (BBF(fi)->fd)
/* The path to log for a call that has a file handle. */
#define FP(p, fi) ((p) ? q(p) : fhq(BBF(fi)->path))

static const char *fhq(const char *path)
{
    static __thread char buf[PATH_MAX + 2];
    snprintf(buf, sizeof buf, "@%s", path);
    return q(buf);
}

/* ---------------------------------------------------------------------------
 * Path resolution
 *
 * The tutorial builds "rootdir + path" as a string and calls lstat() etc.
 * on it. That works, but every call walks the whole backing path again,
 * and if someone swaps a directory in the backing tree for a symlink
 * between the kernel's lookup and our syscall, the string path follows the
 * symlink straight out of the root.
 *
 * Here the parent directory is opened with openat2(RESOLVE_BENEATH |
 * RESOLVE_NO_SYMLINKS), relative to the root descriptor, and the final
 * component is used with the *at() call and AT_SYMLINK_NOFOLLOW / O_NOFOLLOW.
 * No component can be a symlink and nothing can resolve above the root.
 * The kernel already resolves symlinks inside the mount itself (it asks us
 * for readlink and walks the result), so legitimate paths never contain one.
 * ------------------------------------------------------------------------- */

int bb_loc_get(const char *path, struct bb_loc *loc)
{
    loc->dfd = -1;
    loc->owned = 0;
    if (!path || path[0] != '/')
        return -EINVAL;

    const char *slash = strrchr(path, '/');
    const char *base = slash + 1;

    if (*base == '\0') {
        if (slash != path)     /* "a/" : FUSE never sends a trailing slash */
            return -EINVAL;
        loc->dfd = bb_state.rootfd;
        strcpy(loc->name, ".");
        return 0;
    }
    size_t blen = strlen(base);
    if (blen >= sizeof loc->name)
        return -ENAMETOOLONG;
    if (strcmp(base, ".") == 0 || strcmp(base, "..") == 0)
        return -EINVAL;
    memcpy(loc->name, base, blen + 1);

    if (slash == path) {
        loc->dfd = bb_state.rootfd;
        return 0;
    }

    size_t dlen = (size_t)(slash - path) - 1;
    char dir[PATH_MAX];
    if (dlen >= sizeof dir)
        return -ENAMETOOLONG;
    memcpy(dir, path + 1, dlen);
    dir[dlen] = '\0';

    struct open_how how = {
        .flags = O_PATH | O_DIRECTORY | O_CLOEXEC,
        .resolve = RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS | RESOLVE_NO_MAGICLINKS,
    };
    int fd = (int)syscall(SYS_openat2, bb_state.rootfd, dir, &how, sizeof how);
    if (fd < 0)
        return -errno;
    loc->dfd = fd;
    loc->owned = 1;
    return 0;
}

void bb_loc_put(struct bb_loc *loc)
{
    if (loc->owned && loc->dfd >= 0)
        close(loc->dfd);
    loc->dfd = -1;
    loc->owned = 0;
}

/* Opens path itself (not its parent) with the given flags, still confined. */
static int open_path(const char *path, int flags, mode_t mode)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r < 0)
        return r;
    int fd = openat(l.dfd, l.name, flags | O_NOFOLLOW | O_CLOEXEC, mode);
    r = fd < 0 ? -errno : fd;
    bb_loc_put(&l);
    return r;
}

/* ---------------------------------------------------------------------------
 * Ownership
 *
 * The daemon does every syscall with its own credentials. When it runs as
 * root (needed for -o allow_other, so other users can see the mount), a new
 * file would belong to root. Hand it to the caller instead, and keep the
 * parent's group if the parent directory is setgid, like the kernel does.
 * ------------------------------------------------------------------------- */

static void give_to_caller(int dfd, const char *name, int fd)
{
    struct fuse_context *c = log_context();
    if (!c || bb_state.euid != 0)
        return;
    gid_t gid = c->gid;
    struct stat pst;
    if (fstat(dfd, &pst) == 0 && (pst.st_mode & S_ISGID))
        gid = (gid_t)-1;
    if (c->uid == 0 && (gid == 0 || gid == (gid_t)-1))
        return;
    int r = fd >= 0 ? fchown(fd, c->uid, gid)
                    : fchownat(dfd, name, c->uid, gid, AT_SYMLINK_NOFOLLOW);
    if (r < 0)
        log_note("warning: could not give %s to uid %u: %s", q(name),
                 (unsigned)c->uid, strerror(errno));
}

/* ---------------------------------------------------------------------------
 * Operations
 * ------------------------------------------------------------------------- */

static void *bb_init(struct fuse_conn_info *conn, struct fuse_config *cfg)
{
    (void)conn;
    /* Report the backing inode numbers, so hard links show the same st_ino. */
    cfg->use_ino = 1;
    /* Calls on open files may arrive with path == NULL; we use the fd. */
    cfg->nullpath_ok = 1;
    /* hard_remove stays 0 (the libfuse default). Unlinking a file that is
     * still open renames it to .fuse_hiddenXXXX and removes it on release.
     * With hard_remove = 1, read/write keep working through our fd, but fstat
     * fails with ESTALE: the kernel's GETATTR for fstat carries no file
     * handle, and libfuse has no path left for the inode. */
    cfg->hard_remove = 0;
    /* The backing tree can change behind our back, so don't let the kernel
     * cache attributes or lookups (the libfuse passthrough examples do this). */
    cfg->entry_timeout = 0;
    cfg->attr_timeout = 0;
    cfg->negative_timeout = 0;
    log_in_session = 1;
    log_note("mounted");
    return NULL;
}

static void bb_destroy(void *data)
{
    (void)data;
    log_note("unmounted");
    log_in_session = 0;
}

static int bb_getattr(const char *path, struct stat *st, struct fuse_file_info *fi)
{
    int r;
    if (fi) {
        r = NEG(fstat(FH(fi), st));
        log_call(r, "getattr(%s, fh=%d)", FP(path, fi), FH(fi));
        return r;
    }
    struct bb_loc l;
    r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(fstatat(l.dfd, l.name, st, AT_SYMLINK_NOFOLLOW));
        bb_loc_put(&l);
    }
    log_call(r, "getattr(%s)", q(path));
    return r;
}

static int bb_readlink(const char *path, char *buf, size_t size)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        ssize_t n = readlinkat(l.dfd, l.name, buf, size - 1);
        if (n < 0) {
            r = -errno;
        } else {
            buf[n] = '\0';   /* FUSE wants a NUL-terminated string, truncated if needed */
            r = 0;
        }
        bb_loc_put(&l);
    }
    log_call(r, "readlink(%s) -> %s", q(path), r == 0 ? q(buf) : "?");
    return r;
}

static int bb_mknod(const char *path, mode_t mode, dev_t dev)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(mknodat(l.dfd, l.name, mode, dev));
        if (r == 0)
            give_to_caller(l.dfd, l.name, -1);
        bb_loc_put(&l);
    }
    log_call(r, "mknod(%s, 0%o, %ju)", q(path), (unsigned)mode, (uintmax_t)dev);
    return r;
}

static int bb_mkdir(const char *path, mode_t mode)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(mkdirat(l.dfd, l.name, mode));
        if (r == 0)
            give_to_caller(l.dfd, l.name, -1);
        bb_loc_put(&l);
    }
    log_call(r, "mkdir(%s, 0%o)", q(path), (unsigned)mode);
    return r;
}

static int bb_unlink(const char *path)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(unlinkat(l.dfd, l.name, 0));
        bb_loc_put(&l);
    }
    log_call(r, "unlink(%s)", q(path));
    return r;
}

static int bb_rmdir(const char *path)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(unlinkat(l.dfd, l.name, AT_REMOVEDIR));
        bb_loc_put(&l);
    }
    log_call(r, "rmdir(%s)", q(path));
    return r;
}

/* target is stored verbatim; the kernel interprets it when walking the mount. */
static int bb_symlink(const char *target, const char *path)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(symlinkat(target, l.dfd, l.name));
        if (r == 0)
            give_to_caller(l.dfd, l.name, -1);
        bb_loc_put(&l);
    }
    log_call(r, "symlink(%s, %s)", q(target), q(path));
    return r;
}

static int bb_rename(const char *from, const char *to, unsigned int flags)
{
    struct bb_loc a, b;
    int r = bb_loc_get(from, &a);
    if (r == 0) {
        r = bb_loc_get(to, &b);
        if (r == 0) {
            /* flags is RENAME_NOREPLACE or RENAME_EXCHANGE from renameat2(2). */
            r = NEG(renameat2(a.dfd, a.name, b.dfd, b.name, flags));
            bb_loc_put(&b);
        }
        bb_loc_put(&a);
    }
    log_call(r, "rename(%s, %s, flags=%u)", q(from), q(to), flags);
    return r;
}

static int bb_link(const char *from, const char *to)
{
    struct bb_loc a, b;
    int r = bb_loc_get(from, &a);
    if (r == 0) {
        r = bb_loc_get(to, &b);
        if (r == 0) {
            r = NEG(linkat(a.dfd, a.name, b.dfd, b.name, 0));
            bb_loc_put(&b);
        }
        bb_loc_put(&a);
    }
    log_call(r, "link(%s, %s)", q(from), q(to));
    return r;
}

static int bb_chmod(const char *path, mode_t mode, struct fuse_file_info *fi)
{
    int r;
    if (fi) {
        r = NEG(fchmod(FH(fi), mode));
    } else {
        struct bb_loc l;
        r = bb_loc_get(path, &l);
        if (r == 0) {
            /* NOFOLLOW: glibc uses fchmodat2 and refuses symlinks (EOPNOTSUPP). */
            r = NEG(fchmodat(l.dfd, l.name, mode, AT_SYMLINK_NOFOLLOW));
            bb_loc_put(&l);
        }
    }
    log_call(r, "chmod(%s, 0%o)", fi ? FP(path, fi) : q(path), (unsigned)mode);
    return r;
}

static int bb_chown(const char *path, uid_t uid, gid_t gid, struct fuse_file_info *fi)
{
    int r;
    if (fi) {
        r = NEG(fchown(FH(fi), uid, gid));
    } else {
        struct bb_loc l;
        r = bb_loc_get(path, &l);
        if (r == 0) {
            r = NEG(fchownat(l.dfd, l.name, uid, gid, AT_SYMLINK_NOFOLLOW));
            bb_loc_put(&l);
        }
    }
    log_call(r, "chown(%s, %d, %d)", fi ? FP(path, fi) : q(path), (int)uid, (int)gid);
    return r;
}

static int bb_truncate(const char *path, off_t size, struct fuse_file_info *fi)
{
    int r;
    if (fi) {
        r = NEG(ftruncate(FH(fi), size));
    } else {
        int fd = open_path(path, O_WRONLY, 0);
        if (fd < 0) {
            r = fd;
        } else {
            r = NEG(ftruncate(fd, size));
            close(fd);
        }
    }
    log_call(r, "truncate(%s, %jd)", fi ? FP(path, fi) : q(path), (intmax_t)size);
    return r;
}

static int bb_utimens(const char *path, const struct timespec tv[2], struct fuse_file_info *fi)
{
    int r;
    if (fi) {
        r = NEG(futimens(FH(fi), tv));
    } else {
        struct bb_loc l;
        r = bb_loc_get(path, &l);
        if (r == 0) {
            r = NEG(utimensat(l.dfd, l.name, tv, AT_SYMLINK_NOFOLLOW));
            bb_loc_put(&l);
        }
    }
    log_call(r, "utimens(%s)", fi ? FP(path, fi) : q(path));
    return r;
}

static int bb_open(const char *path, struct fuse_file_info *fi)
{
    int fd = open_path(path, fi->flags & ~O_CREAT, 0);
    if (fd >= 0) {
        struct bb_file *f = file_new(fd, path);
        if (!f) {
            close(fd);
            fd = -ENOMEM;
        } else {
            fi->fh = (uint64_t)(uintptr_t)f;
        }
    }
    log_call(fd, "open(%s, flags=0%o)", q(path), (unsigned)fi->flags);
    return fd < 0 ? fd : 0;
}

static int bb_create(const char *path, mode_t mode, struct fuse_file_info *fi)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        int fd = openat(l.dfd, l.name, fi->flags | O_CREAT | O_NOFOLLOW | O_CLOEXEC, mode);
        struct bb_file *f = NULL;
        if (fd < 0) {
            r = -errno;
        } else if (!(f = file_new(fd, path))) {
            unlinkat(l.dfd, l.name, 0);
            close(fd);
            r = -ENOMEM;
        } else {
            fi->fh = (uint64_t)(uintptr_t)f;
            give_to_caller(l.dfd, l.name, fd);
            r = fd;
        }
        bb_loc_put(&l);
    }
    log_call(r, "create(%s, 0%o, flags=0%o)", q(path), (unsigned)mode, (unsigned)fi->flags);
    return r < 0 ? r : 0;
}

static int bb_read(const char *path, char *buf, size_t size, off_t off, struct fuse_file_info *fi)
{
    ssize_t n = pread(FH(fi), buf, size, off);
    int r = n < 0 ? -errno : (int)n;
    log_call(r, "read(%s, size=%zu, off=%jd, fh=%d)", FP(path, fi), size, (intmax_t)off, FH(fi));
    return r;
}

static int bb_write(const char *path, const char *buf, size_t size, off_t off,
                    struct fuse_file_info *fi)
{
    ssize_t n = pwrite(FH(fi), buf, size, off);
    int r = n < 0 ? -errno : (int)n;
    log_call(r, "write(%s, size=%zu, off=%jd, fh=%d)", FP(path, fi), size, (intmax_t)off, FH(fi));
    return r;
}

static int bb_statfs(const char *path, struct statvfs *sv)
{
    int r = NEG(fstatvfs(bb_state.rootfd, sv));
    log_call(r, "statfs(%s)", q(path));
    return r;
}

/* flush runs on every close(2) of a descriptor for the file, including dups.
 * Closing a dup of our fd releases POSIX locks the caller took through us and
 * reports delayed write errors (NFS-style backing stores), without closing
 * the fd itself; that only happens in release. */
static int bb_flush(const char *path, struct fuse_file_info *fi)
{
    int d = dup(FH(fi));
    int r = d < 0 ? -errno : NEG(close(d));
    log_call(r, "flush(%s, fh=%d)", FP(path, fi), FH(fi));
    return r;
}

static int bb_release(const char *path, struct fuse_file_info *fi)
{
    struct bb_file *f = BBF(fi);
    int r = NEG(close(f->fd));
    log_call(r, "release(%s, fh=%d)", FP(path, fi), f->fd);
    free(f);
    return 0;
}

static int bb_fsync(const char *path, int datasync, struct fuse_file_info *fi)
{
    int r = NEG(datasync ? fdatasync(FH(fi)) : fsync(FH(fi)));
    log_call(r, "fsync(%s, datasync=%d)", FP(path, fi), datasync);
    return r;
}

/* There are no *at() xattr calls in glibc 2.39, so open the target with
 * O_PATH (confined, no symlink following) and name it through /proc. */
static int xattr_target(const char *path, char out[32])
{
    int fd = open_path(path, O_PATH, 0);
    if (fd < 0)
        return fd;
    snprintf(out, 32, "/proc/self/fd/%d", fd);
    return fd;
}

static int bb_setxattr(const char *path, const char *name, const char *value,
                       size_t size, int flags)
{
    char p[32];
    int fd = xattr_target(path, p);
    int r = fd;
    if (fd >= 0) {
        r = NEG(setxattr(p, name, value, size, flags));
        close(fd);
    }
    log_call(r, "setxattr(%s, %s, %s, flags=%d)", q(path), q(name), qn(value, size), flags);
    return r;
}

static int bb_getxattr(const char *path, const char *name, char *value, size_t size)
{
    char p[32];
    int fd = xattr_target(path, p);
    int r = fd;
    if (fd >= 0) {
        ssize_t n = getxattr(p, name, value, size);
        r = n < 0 ? -errno : (int)n;
        close(fd);
    }
    log_call(r, "getxattr(%s, %s, size=%zu)", q(path), q(name), size);
    return r;
}

static int bb_listxattr(const char *path, char *list, size_t size)
{
    char p[32];
    int fd = xattr_target(path, p);
    int r = fd;
    if (fd >= 0) {
        ssize_t n = listxattr(p, list, size);
        r = n < 0 ? -errno : (int)n;
        close(fd);
    }
    log_call(r, "listxattr(%s, size=%zu)", q(path), size);
    return r;
}

static int bb_removexattr(const char *path, const char *name)
{
    char p[32];
    int fd = xattr_target(path, p);
    int r = fd;
    if (fd >= 0) {
        r = NEG(removexattr(p, name));
        close(fd);
    }
    log_call(r, "removexattr(%s, %s)", q(path), q(name));
    return r;
}

/* An open directory. telldir() cookies are passed to the kernel as d_off, so
 * a listing too big for one reply resumes exactly where the last one stopped. */
struct bb_dir {
    DIR *dp;
    struct dirent *entry;   /* read but not yet accepted by the filler */
    off_t offset;
    char path[];
};

#define DP(p, d) ((p) ? q(p) : fhq((d)->path))

static int bb_opendir(const char *path, struct fuse_file_info *fi)
{
    int r;
    int fd = open_path(path, O_RDONLY | O_DIRECTORY, 0);
    if (fd < 0) {
        r = fd;
    } else {
        size_t plen = strlen(path) + 1;
        struct bb_dir *d = calloc(1, sizeof *d + plen);
        if (d)
            memcpy(d->path, path, plen);
        if (!d) {
            close(fd);
            r = -ENOMEM;
        } else if (!(d->dp = fdopendir(fd))) {
            r = -errno;
            close(fd);
            free(d);
        } else {
            fi->fh = (uint64_t)(uintptr_t)d;
            r = 0;
        }
    }
    log_call(r, "opendir(%s)", q(path));
    return r;
}

static int bb_readdir(const char *path, void *buf, fuse_fill_dir_t filler, off_t off,
                      struct fuse_file_info *fi, enum fuse_readdir_flags flags)
{
    (void)flags;
    struct bb_dir *d = (struct bb_dir *)(uintptr_t)fi->fh;
    int count = 0;

    if (off != d->offset) {
        seekdir(d->dp, off);
        d->entry = NULL;
        d->offset = off;
    }
    for (;;) {
        if (!d->entry) {
            errno = 0;
            d->entry = readdir(d->dp);
            if (!d->entry) {
                if (errno) {
                    int r = -errno;
                    log_call(r, "readdir(%s, off=%jd)", DP(path, d), (intmax_t)off);
                    return r;
                }
                break;
            }
        }
        struct stat st = { 0 };
        st.st_ino = d->entry->d_ino;
        st.st_mode = (mode_t)DTTOIF(d->entry->d_type);
        off_t next = telldir(d->dp);
        if (filler(buf, d->entry->d_name, &st, next, 0))
            break;          /* reply buffer full; keep this entry for next time */
        d->entry = NULL;
        d->offset = next;
        count++;
    }
    log_call(count, "readdir(%s, off=%jd)", DP(path, d), (intmax_t)off);
    return 0;
}

static int bb_releasedir(const char *path, struct fuse_file_info *fi)
{
    struct bb_dir *d = (struct bb_dir *)(uintptr_t)fi->fh;
    log_call(0, "releasedir(%s)", DP(path, d));
    closedir(d->dp);
    free(d);
    return 0;
}

static int bb_fsyncdir(const char *path, int datasync, struct fuse_file_info *fi)
{
    struct bb_dir *d = (struct bb_dir *)(uintptr_t)fi->fh;
    int fd = dirfd(d->dp);
    int r = NEG(datasync ? fdatasync(fd) : fsync(fd));
    log_call(r, "fsyncdir(%s, datasync=%d)", DP(path, d), datasync);
    return r;
}

/* Only called without -o default_permissions; main() always adds that, so the
 * kernel checks permissions against the caller. Kept for completeness. */
static int bb_access(const char *path, int mask)
{
    struct bb_loc l;
    int r = bb_loc_get(path, &l);
    if (r == 0) {
        r = NEG(faccessat(l.dfd, l.name, mask, AT_SYMLINK_NOFOLLOW));
        bb_loc_put(&l);
    }
    log_call(r, "access(%s, %d)", q(path), mask);
    return r;
}

static int bb_fallocate(const char *path, int mode, off_t off, off_t len,
                        struct fuse_file_info *fi)
{
    int r = NEG(fallocate(FH(fi), mode, off, len));
    log_call(r, "fallocate(%s, mode=%d, off=%jd, len=%jd)", FP(path, fi), mode,
             (intmax_t)off, (intmax_t)len);
    return r;
}

static off_t bb_lseek(const char *path, off_t off, int whence, struct fuse_file_info *fi)
{
    off_t r = lseek(FH(fi), off, whence);
    if (r < 0)
        r = -errno;
    log_call(r, "lseek(%s, %jd, whence=%d)", FP(path, fi), (intmax_t)off, whence);
    return r;
}

static ssize_t bb_copy_file_range(const char *in, struct fuse_file_info *fi_in, off_t off_in,
                                  const char *out, struct fuse_file_info *fi_out,
                                  off_t off_out, size_t len, int flags)
{
    loff_t a = off_in, b = off_out;
    ssize_t r = copy_file_range(FH(fi_in), &a, FH(fi_out), &b, len, (unsigned)flags);
    if (r < 0)
        r = -errno;
    log_call(r, "copy_file_range(%s, %jd, %s, %jd, len=%zu)", FP(in, fi_in),
             (intmax_t)off_in, FP(out, fi_out), (intmax_t)off_out, len);
    return r;
}

const struct fuse_operations bb_ops = {
    .init            = bb_init,
    .destroy         = bb_destroy,
    .getattr         = bb_getattr,
    .readlink        = bb_readlink,
    .mknod           = bb_mknod,
    .mkdir           = bb_mkdir,
    .unlink          = bb_unlink,
    .rmdir           = bb_rmdir,
    .symlink         = bb_symlink,
    .rename          = bb_rename,
    .link            = bb_link,
    .chmod           = bb_chmod,
    .chown           = bb_chown,
    .truncate        = bb_truncate,
    .utimens         = bb_utimens,
    .open            = bb_open,
    .create          = bb_create,
    .read            = bb_read,
    .write           = bb_write,
    .statfs          = bb_statfs,
    .flush           = bb_flush,
    .release         = bb_release,
    .fsync           = bb_fsync,
    .setxattr        = bb_setxattr,
    .getxattr        = bb_getxattr,
    .listxattr       = bb_listxattr,
    .removexattr     = bb_removexattr,
    .opendir         = bb_opendir,
    .readdir         = bb_readdir,
    .releasedir      = bb_releasedir,
    .fsyncdir        = bb_fsyncdir,
    .access          = bb_access,
    .fallocate       = bb_fallocate,
    .lseek           = bb_lseek,
    .copy_file_range = bb_copy_file_range,
};
