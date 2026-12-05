/* ops.c - decode FUSE requests, perform them on the backing tree, reply.
 *
 * Every request starts with a struct fuse_in_header (opcode, unique id,
 * nodeid, caller uid/gid/pid) followed by an opcode-specific argument struct
 * and sometimes NUL-terminated names or raw data. Every reply starts with a
 * struct fuse_out_header (length, -errno, the same unique id), followed by an
 * opcode-specific payload. FORGET, BATCH_FORGET and INTERRUPT get no reply.
 *
 * Backing files are reached through each node's O_PATH fd: *at() calls take
 * it as a directory fd, and operations that need a real open file reopen it
 * through /proc/self/fd/N. */
#include "bbfs.h"

#include <dirent.h>
#include <errno.h>
#include <fcntl.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/uio.h>
#include <sys/xattr.h>
#include <unistd.h>

/* ---- replies ------------------------------------------------------------ */

static void send_reply(struct fs *fs, const struct fuse_in_header *h, int err,
                       const void *a, size_t alen, const void *b, size_t blen)
{
    struct fuse_out_header out = {
        .len = (uint32_t)(sizeof out + (err ? 0 : alen + blen)),
        .error = err,
        .unique = h->unique,
    };
    struct iovec iov[3] = {
        { &out, sizeof out },
        { (void *)a, err ? 0 : alen },
        { (void *)b, err ? 0 : blen },
    };
    /* ENOENT here means the request was interrupted and the kernel no longer
     * waits for the answer. Nothing useful to do about other errors either. */
    if (writev(fs->devfd, iov, 3) < 0 && errno != ENOENT)
        log_msg("    reply to %llu failed: %s", (unsigned long long)h->unique, strerror(errno));
}

static void reply_err(struct fs *fs, const struct fuse_in_header *h, int err)
{
    if (err)
        log_msg("    -> %s", strerror(-err));
    send_reply(fs, h, err, NULL, 0, NULL, 0);
}

static void reply_ok(struct fs *fs, const struct fuse_in_header *h, const void *p, size_t n)
{
    send_reply(fs, h, 0, p, n, NULL, 0);
}

/* ---- helpers ------------------------------------------------------------ */

#define PROC_FD(buf, fd) snprintf((buf), sizeof(buf), "/proc/self/fd/%d", (fd))

static void fill_attr(struct fuse_attr *a, const struct stat *st)
{
    memset(a, 0, sizeof *a);
    a->ino = st->st_ino;
    a->size = (uint64_t)st->st_size;
    a->blocks = (uint64_t)st->st_blocks;
    a->atime = (uint64_t)st->st_atim.tv_sec;
    a->mtime = (uint64_t)st->st_mtim.tv_sec;
    a->ctime = (uint64_t)st->st_ctim.tv_sec;
    a->atimensec = (uint32_t)st->st_atim.tv_nsec;
    a->mtimensec = (uint32_t)st->st_mtim.tv_nsec;
    a->ctimensec = (uint32_t)st->st_ctim.tv_nsec;
    a->mode = st->st_mode;
    a->nlink = (uint32_t)st->st_nlink;
    a->uid = st->st_uid;
    a->gid = st->st_gid;
    a->rdev = (uint32_t)st->st_rdev;
    a->blksize = (uint32_t)st->st_blksize;
}

static void split_timeout(double t, uint64_t *sec, uint32_t *nsec)
{
    *sec = (uint64_t)t;
    *nsec = (uint32_t)((t - (double)*sec) * 1e9);
}

static int stat_node(const struct node *n, struct stat *st)
{
    return fstatat(n->fd, "", st, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW) ? -errno : 0;
}

/* Take the NUL-terminated string at *p, which must end before `end`. */
static const char *take_name(const char **p, const char *end)
{
    const char *s = *p;
    const char *nul = s < end ? memchr(s, '\0', (size_t)(end - s)) : NULL;
    if (!nul || nul == s)
        return NULL;
    *p = nul + 1;
    return s;
}

/* Resolve `name` in `parent`, find or create its node, and take one kernel
 * reference on it. Every successful LOOKUP/MKNOD/MKDIR/SYMLINK/LINK/CREATE
 * reply adds exactly one reference, which the kernel later returns via
 * FORGET. Getting this count wrong either leaks nodes or frees ones the
 * kernel still uses. */
static int do_lookup(struct fs *fs, struct node *parent, const char *name, struct fuse_entry_out *e)
{
    int fd = openat(parent->fd, name, O_PATH | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0)
        return -errno;
    struct stat st;
    if (fstatat(fd, "", &st, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW) < 0) {
        int err = -errno;
        close(fd);
        return err;
    }
    struct node *n = nodes_find(&fs->nodes, st.st_dev, st.st_ino);
    if (n) {
        close(fd);
    } else if (!(n = nodes_insert(&fs->nodes, st.st_dev, st.st_ino, fd))) {
        close(fd);
        return -ENOMEM;
    }
    n->nlookup++;

    memset(e, 0, sizeof *e);
    e->nodeid = n->nodeid;
    split_timeout(fs->timeout, &e->entry_valid, &e->entry_valid_nsec);
    split_timeout(fs->timeout, &e->attr_valid, &e->attr_valid_nsec);
    fill_attr(&e->attr, &st);
    log_msg("    -> node %llu (nlookup %llu)", (unsigned long long)n->nodeid,
            (unsigned long long)n->nlookup);
    return 0;
}

static void reply_entry(struct fs *fs, const struct fuse_in_header *h, struct node *parent,
                        const char *name)
{
    struct fuse_entry_out e;
    int err = do_lookup(fs, parent, name, &e);
    if (err)
        reply_err(fs, h, err);
    else
        reply_ok(fs, h, &e, sizeof e);
}

static void reply_attr(struct fs *fs, const struct fuse_in_header *h, struct node *n)
{
    struct stat st;
    int err = stat_node(n, &st);
    if (err) {
        reply_err(fs, h, err);
        return;
    }
    struct fuse_attr_out out;
    memset(&out, 0, sizeof out);
    split_timeout(fs->timeout, &out.attr_valid, &out.attr_valid_nsec);
    fill_attr(&out.attr, &st);
    reply_ok(fs, h, &out, sizeof out);
}

/* An open directory: the DIR stream plus the one entry that did not fit in
 * the previous READDIR reply, so it is not lost between calls. */
struct dirh {
    DIR *dp;
    off_t offset;
    struct dirent *pending;
};

/* ---- handlers ----------------------------------------------------------- */

typedef void handler_fn(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                        const char *arg, const char *end);

#define NEED(type)                                   \
    const type *in = (const type *)arg;              \
    if ((size_t)(end - arg) < sizeof *in) {          \
        reply_err(fs, h, -EINVAL);                   \
        return;                                      \
    }

static void op_init(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                    const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_init_in);
    struct fuse_init_out out;
    memset(&out, 0, sizeof out);
    out.major = FUSE_KERNEL_VERSION;
    out.minor = FUSE_KERNEL_MINOR_VERSION;
    log_msg("    kernel speaks %u.%u, we speak %u.%u", in->major, in->minor, out.major, out.minor);

    if (in->major > FUSE_KERNEL_VERSION) {
        /* Newer major: answer with ours and the kernel retries INIT. */
        reply_ok(fs, h, &out, sizeof out);
        return;
    }
    if (in->major < FUSE_KERNEL_VERSION || in->minor < 12) {
        reply_err(fs, h, -EPROTO);
        return;
    }
    if (in->minor < out.minor)
        out.minor = in->minor;
    fs->proto_minor = out.minor;

    /* Ask only for features the kernel offered and we handle:
     *  ASYNC_READ    - let the kernel issue readahead without serialising
     *  ATOMIC_O_TRUNC- send O_TRUNC to OPEN instead of a separate SETATTR
     *  BIG_WRITES    - writes larger than one page (implied on new kernels) */
    uint32_t want = FUSE_ASYNC_READ | FUSE_ATOMIC_O_TRUNC | FUSE_BIG_WRITES;
    out.flags = in->flags & want;
    out.max_readahead = in->max_readahead;
    out.max_background = 16;
    out.congestion_threshold = 12;
    out.max_write = BBFS_MAX_WRITE;
    out.time_gran = 1; /* nanosecond timestamps */

    size_t len = sizeof out;
    if (out.minor < 23)
        len = FUSE_COMPAT_22_INIT_OUT_SIZE;
    fs->initialized = 1;
    reply_ok(fs, h, &out, len);
}

static void op_destroy(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    (void)n, (void)arg, (void)end;
    fs->destroyed = 1;
    reply_ok(fs, h, NULL, 0);
}

static void op_lookup(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    const char *name = take_name(&arg, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\"", name);
    reply_entry(fs, h, n, name);
}

static void op_forget(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_forget_in);
    log_msg("    nlookup-=%llu", (unsigned long long)in->nlookup);
    nodes_forget(&fs->nodes, h->nodeid, in->nlookup);
    /* no reply */
}

static void op_batch_forget(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                            const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_batch_forget_in);
    const struct fuse_forget_one *one = (const void *)(in + 1);
    size_t room = (size_t)(end - (const char *)one) / sizeof *one;
    uint32_t count = in->count < room ? in->count : (uint32_t)room;
    log_msg("    %u nodes", count);
    for (uint32_t i = 0; i < count; i++)
        nodes_forget(&fs->nodes, one[i].nodeid, one[i].nlookup);
    (void)h; /* no reply */
}

static void op_getattr(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    (void)arg, (void)end;
    reply_attr(fs, h, n);
}

static void op_setattr(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    NEED(struct fuse_setattr_in);
    char proc[64];
    PROC_FD(proc, n->fd);
    int fh = (in->valid & FATTR_FH) ? (int)in->fh : -1;

    if (in->valid & FATTR_MODE) {
        log_msg("    mode=%04o", in->mode & 07777);
        /* chmod does not work on an O_PATH fd directly; go through /proc. */
        if ((fh >= 0 ? fchmod(fh, in->mode) : chmod(proc, in->mode)) < 0)
            goto fail;
    }
    if (in->valid & (FATTR_UID | FATTR_GID)) {
        uid_t uid = (in->valid & FATTR_UID) ? in->uid : (uid_t)-1;
        gid_t gid = (in->valid & FATTR_GID) ? in->gid : (gid_t)-1;
        log_msg("    uid=%d gid=%d", (int)uid, (int)gid);
        if (fchownat(n->fd, "", uid, gid, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW) < 0)
            goto fail;
    }
    if (in->valid & FATTR_SIZE) {
        log_msg("    size=%llu", (unsigned long long)in->size);
        if ((fh >= 0 ? ftruncate(fh, (off_t)in->size) : truncate(proc, (off_t)in->size)) < 0)
            goto fail;
    }
    if (in->valid & (FATTR_ATIME | FATTR_MTIME | FATTR_ATIME_NOW | FATTR_MTIME_NOW)) {
        struct timespec ts[2] = { { 0, UTIME_OMIT }, { 0, UTIME_OMIT } };
        if (in->valid & FATTR_ATIME_NOW)
            ts[0].tv_nsec = UTIME_NOW;
        else if (in->valid & FATTR_ATIME)
            ts[0] = (struct timespec){ (time_t)in->atime, (long)in->atimensec };
        if (in->valid & FATTR_MTIME_NOW)
            ts[1].tv_nsec = UTIME_NOW;
        else if (in->valid & FATTR_MTIME)
            ts[1] = (struct timespec){ (time_t)in->mtime, (long)in->mtimensec };
        log_msg("    times");
        int r = fh >= 0 ? futimens(fh, ts)
                        : utimensat(n->fd, "", ts, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW);
        if (r < 0 && errno == EINVAL && fh < 0) /* kernels before 5.8 */
            r = utimensat(AT_FDCWD, proc, ts, 0);
        if (r < 0)
            goto fail;
    }
    reply_attr(fs, h, n);
    return;
fail:
    reply_err(fs, h, -errno);
}

static void op_readlink(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                        const char *arg, const char *end)
{
    (void)arg, (void)end;
    char buf[PATH_MAX];
    ssize_t r = readlinkat(n->fd, "", buf, sizeof buf);
    if (r < 0)
        reply_err(fs, h, -errno);
    else if ((size_t)r == sizeof buf)
        reply_err(fs, h, -ENAMETOOLONG);
    else
        reply_ok(fs, h, buf, (size_t)r);
}

static void op_mknod(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                     const char *arg, const char *end)
{
    NEED(struct fuse_mknod_in);
    const char *p = (const char *)(in + 1);
    const char *name = take_name(&p, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\" mode=%06o", name, in->mode);
    if (mknodat(n->fd, name, in->mode, in->rdev) < 0)
        reply_err(fs, h, -errno);
    else
        reply_entry(fs, h, n, name);
}

static void op_mkdir(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                     const char *arg, const char *end)
{
    NEED(struct fuse_mkdir_in);
    const char *p = (const char *)(in + 1);
    const char *name = take_name(&p, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\" mode=%04o", name, in->mode & 07777);
    if (mkdirat(n->fd, name, in->mode) < 0)
        reply_err(fs, h, -errno);
    else
        reply_entry(fs, h, n, name);
}

static void op_symlink(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    /* Payload: new name, then the link target. */
    const char *name = take_name(&arg, end);
    const char *target = name ? take_name(&arg, end) : NULL;
    if (!target) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\" -> \"%s\"", name, target);
    if (symlinkat(target, n->fd, name) < 0)
        reply_err(fs, h, -errno);
    else
        reply_entry(fs, h, n, name);
}

static void remove_entry(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                         const char *arg, const char *end, int flags)
{
    const char *name = take_name(&arg, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\"", name);
    /* The node, if the kernel still references it, keeps its O_PATH fd and
     * stays usable for open files; FORGET will release it later. */
    reply_err(fs, h, unlinkat(n->fd, name, flags) < 0 ? -errno : 0);
}

static void op_unlink(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    remove_entry(fs, h, n, arg, end, 0);
}

static void op_rmdir(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                     const char *arg, const char *end)
{
    remove_entry(fs, h, n, arg, end, AT_REMOVEDIR);
}

static void do_rename(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      uint64_t newdir, uint32_t flags, const char *p, const char *end)
{
    const char *oldname = take_name(&p, end);
    const char *newname = oldname ? take_name(&p, end) : NULL;
    struct node *nd = nodes_get(&fs->nodes, newdir);
    if (!newname || !nd) {
        reply_err(fs, h, newname ? -ENOENT : -EINVAL);
        return;
    }
    char path[PATH_MAX];
    log_msg("    \"%s\" -> \"%s\" in %s, flags=%u", oldname, newname,
            log_node_path(nd, path, sizeof path), flags);
    /* Nodes are keyed by inode, not by path, so nothing in our table moves. */
    int r = renameat2(n->fd, oldname, nd->fd, newname, flags);
    reply_err(fs, h, r < 0 ? -errno : 0);
}

static void op_rename(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    NEED(struct fuse_rename_in);
    do_rename(fs, h, n, in->newdir, 0, (const char *)(in + 1), end);
}

static void op_rename2(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    NEED(struct fuse_rename2_in);
    do_rename(fs, h, n, in->newdir, in->flags, (const char *)(in + 1), end);
}

static void op_link(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                    const char *arg, const char *end)
{
    /* Here h->nodeid is the new parent; in->oldnodeid is the existing file. */
    NEED(struct fuse_link_in);
    const char *p = (const char *)(in + 1);
    const char *name = take_name(&p, end);
    struct node *old = nodes_get(&fs->nodes, in->oldnodeid);
    if (!name || !old) {
        reply_err(fs, h, name ? -ENOENT : -EINVAL);
        return;
    }
    char path[PATH_MAX], proc[64];
    log_msg("    %s as \"%s\"", log_node_path(old, path, sizeof path), name);
    PROC_FD(proc, old->fd);
    /* linkat(fd, "", ..., AT_EMPTY_PATH) needs CAP_DAC_READ_SEARCH; following
     * the /proc magic link works for any user. */
    if (linkat(AT_FDCWD, proc, n->fd, name, AT_SYMLINK_FOLLOW) < 0)
        reply_err(fs, h, -errno);
    else
        reply_entry(fs, h, n, name);
}

static void op_open(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                    const char *arg, const char *end)
{
    NEED(struct fuse_open_in);
    char proc[64];
    PROC_FD(proc, n->fd);
    int flags = (int)(in->flags & ~(uint32_t)(O_NOFOLLOW | O_CREAT | O_EXCL | O_NOCTTY));
    int fd = open(proc, flags | O_CLOEXEC);
    if (fd < 0) {
        reply_err(fs, h, -errno);
        return;
    }
    log_msg("    flags=0%o -> fh %d", in->flags, fd);
    struct fuse_open_out out = { .fh = (uint64_t)fd };
    reply_ok(fs, h, &out, sizeof out);
}

static void op_create(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    NEED(struct fuse_create_in);
    const char *p = (const char *)(in + 1);
    const char *name = take_name(&p, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    int flags = (int)(in->flags & ~(uint32_t)O_NOFOLLOW) | O_CREAT | O_CLOEXEC;
    int fd = openat(n->fd, name, flags, in->mode);
    if (fd < 0) {
        log_msg("    name=\"%s\"", name);
        reply_err(fs, h, -errno);
        return;
    }
    log_msg("    name=\"%s\" mode=%04o flags=0%o -> fh %d", name, in->mode & 07777, in->flags, fd);
    struct {
        struct fuse_entry_out e;
        struct fuse_open_out o;
    } out;
    memset(&out, 0, sizeof out);
    int err = do_lookup(fs, n, name, &out.e);
    if (err) {
        close(fd);
        reply_err(fs, h, err);
        return;
    }
    out.o.fh = (uint64_t)fd;
    reply_ok(fs, h, &out, sizeof out);
}

static void op_read(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                    const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_read_in);
    size_t size = in->size < BBFS_MAX_WRITE ? in->size : BBFS_MAX_WRITE;
    log_msg("    fh=%llu size=%zu offset=%llu", (unsigned long long)in->fh, size,
            (unsigned long long)in->offset);
    ssize_t r = pread((int)in->fh, fs->out, size, (off_t)in->offset);
    if (r < 0)
        reply_err(fs, h, -errno);
    else
        reply_ok(fs, h, fs->out, (size_t)r);
}

static void op_write(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                     const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_write_in);
    const char *data = (const char *)(in + 1);
    if ((size_t)(end - data) < in->size) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    fh=%llu size=%u offset=%llu", (unsigned long long)in->fh, in->size,
            (unsigned long long)in->offset);
    size_t done = 0;
    while (done < in->size) {
        ssize_t w = pwrite((int)in->fh, data + done, in->size - done, (off_t)(in->offset + done));
        if (w < 0) {
            if (errno == EINTR)
                continue;
            if (done == 0) {
                reply_err(fs, h, -errno);
                return;
            }
            break; /* report the short write */
        }
        done += (size_t)w;
    }
    struct fuse_write_out out = { .size = (uint32_t)done };
    reply_ok(fs, h, &out, sizeof out);
}

static void op_statfs(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    (void)arg, (void)end;
    struct statvfs sv;
    if (fstatvfs(n->fd, &sv) < 0) {
        reply_err(fs, h, -errno);
        return;
    }
    struct fuse_statfs_out out;
    memset(&out, 0, sizeof out);
    out.st.blocks = sv.f_blocks;
    out.st.bfree = sv.f_bfree;
    out.st.bavail = sv.f_bavail;
    out.st.files = sv.f_files;
    out.st.ffree = sv.f_ffree;
    out.st.bsize = (uint32_t)sv.f_bsize;
    out.st.namelen = (uint32_t)sv.f_namemax;
    out.st.frsize = (uint32_t)sv.f_frsize;
    reply_ok(fs, h, &out, sizeof out);
}

static void op_release(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_release_in);
    log_msg("    fh=%llu", (unsigned long long)in->fh);
    close((int)in->fh);
    reply_ok(fs, h, NULL, 0);
}

static void op_flush(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                     const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_flush_in);
    /* FLUSH runs on every close() of a file descriptor (there can be many per
     * open, after dup/fork). Closing a duplicate reports deferred write errors
     * from the backing fs without releasing our handle. */
    int dupfd = dup((int)in->fh);
    reply_err(fs, h, dupfd < 0 || close(dupfd) < 0 ? -errno : 0);
}

static void op_fsync(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                     const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_fsync_in);
    int fd = (int)in->fh;
    if (h->opcode == FUSE_FSYNCDIR)
        fd = dirfd(((struct dirh *)(uintptr_t)in->fh)->dp);
    int r = (in->fsync_flags & FUSE_FSYNC_FDATASYNC) ? fdatasync(fd) : fsync(fd);
    reply_err(fs, h, r < 0 ? -errno : 0);
}

static void op_opendir(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    (void)arg, (void)end;
    struct dirh *d = calloc(1, sizeof *d);
    int fd = d ? openat(n->fd, ".", O_RDONLY | O_DIRECTORY | O_CLOEXEC) : -1;
    if (fd < 0 || !(d->dp = fdopendir(fd))) {
        int err = d ? -errno : -ENOMEM;
        if (fd >= 0)
            close(fd);
        free(d);
        reply_err(fs, h, err);
        return;
    }
    struct fuse_open_out out = { .fh = (uint64_t)(uintptr_t)d };
    reply_ok(fs, h, &out, sizeof out);
}

static void op_readdir(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                       const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_read_in);
    struct dirh *d = (struct dirh *)(uintptr_t)in->fh;
    size_t cap = in->size < BBFS_MAX_WRITE ? in->size : BBFS_MAX_WRITE;

    /* The kernel resumes from the `off` of the last entry it consumed. If
     * that is not where our stream is, seek (lseek/rewinddir on the mount). */
    if ((off_t)in->offset != d->offset) {
        seekdir(d->dp, (long)in->offset);
        d->pending = NULL;
        d->offset = (off_t)in->offset;
    }
    size_t pos = 0;
    unsigned count = 0;
    for (;;) {
        if (!d->pending) {
            errno = 0;
            d->pending = readdir(d->dp);
            if (!d->pending) {
                if (errno && pos == 0) {
                    reply_err(fs, h, -errno);
                    return;
                }
                break;
            }
        }
        struct dirent *e = d->pending;
        size_t namelen = strlen(e->d_name);
        size_t entlen = FUSE_DIRENT_ALIGN(FUSE_NAME_OFFSET + namelen);
        if (pos + entlen > cap)
            break; /* keep e pending for the next READDIR */
        off_t next = telldir(d->dp);
        struct fuse_dirent *fde = (struct fuse_dirent *)(fs->out + pos);
        memset(fde, 0, entlen);
        fde->ino = e->d_ino;
        fde->off = (uint64_t)next;
        fde->namelen = (uint32_t)namelen;
        fde->type = e->d_type;
        memcpy(fde->name, e->d_name, namelen);
        pos += entlen;
        count++;
        d->pending = NULL;
        d->offset = next;
    }
    log_msg("    offset=%llu -> %u entries", (unsigned long long)in->offset, count);
    reply_ok(fs, h, fs->out, pos);
}

static void op_releasedir(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                          const char *arg, const char *end)
{
    (void)n;
    NEED(struct fuse_release_in);
    struct dirh *d = (struct dirh *)(uintptr_t)in->fh;
    closedir(d->dp);
    free(d);
    reply_ok(fs, h, NULL, 0);
}

static void op_access(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                      const char *arg, const char *end)
{
    NEED(struct fuse_access_in);
    char proc[64];
    PROC_FD(proc, n->fd);
    log_msg("    mask=%o", in->mask);
    reply_err(fs, h, faccessat(AT_FDCWD, proc, (int)in->mask, 0) < 0 ? -errno : 0);
}

/* xattrs go through the /proc path, which acts on the inode itself. Symlinks
 * cannot carry user xattrs on Linux, and following their /proc entry would
 * land on the link's target, so they are reported as having none. */
static int is_symlink(const struct node *n)
{
    struct stat st;
    return stat_node(n, &st) == 0 && S_ISLNK(st.st_mode);
}

static void op_setxattr(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                        const char *arg, const char *end)
{
    /* We never negotiate FUSE_SETXATTR_EXT, so the kernel sends the short,
     * 8-byte form of fuse_setxattr_in. */
    if ((size_t)(end - arg) < FUSE_COMPAT_SETXATTR_IN_SIZE) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    const struct fuse_setxattr_in *in = (const void *)arg;
    const char *p = arg + FUSE_COMPAT_SETXATTR_IN_SIZE;
    const char *name = take_name(&p, end);
    if (!name || (size_t)(end - p) < in->size) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\" size=%u", name, in->size);
    if (is_symlink(n)) {
        reply_err(fs, h, -EPERM);
        return;
    }
    char proc[64];
    PROC_FD(proc, n->fd);
    reply_err(fs, h, setxattr(proc, name, p, in->size, (int)in->flags) < 0 ? -errno : 0);
}

/* GETXATTR and LISTXATTR share a protocol: size 0 asks "how big?", otherwise
 * the reply carries the data or fails with ERANGE. */
static void xattr_reply(struct fs *fs, const struct fuse_in_header *h, uint32_t size, ssize_t r)
{
    if (r < 0) {
        reply_err(fs, h, -errno);
    } else if (size == 0) {
        struct fuse_getxattr_out out = { .size = (uint32_t)r };
        reply_ok(fs, h, &out, sizeof out);
    } else {
        reply_ok(fs, h, fs->out, (size_t)r);
    }
}

static void op_getxattr(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                        const char *arg, const char *end)
{
    NEED(struct fuse_getxattr_in);
    const char *p = (const char *)(in + 1);
    const char *name = take_name(&p, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\" size=%u", name, in->size);
    if (is_symlink(n)) {
        reply_err(fs, h, -ENODATA);
        return;
    }
    char proc[64];
    PROC_FD(proc, n->fd);
    uint32_t size = in->size < BBFS_MAX_WRITE ? in->size : BBFS_MAX_WRITE;
    xattr_reply(fs, h, in->size, getxattr(proc, name, size ? fs->out : NULL, size));
}

static void op_listxattr(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                         const char *arg, const char *end)
{
    NEED(struct fuse_getxattr_in);
    if (is_symlink(n)) {
        xattr_reply(fs, h, in->size, 0);
        return;
    }
    char proc[64];
    PROC_FD(proc, n->fd);
    uint32_t size = in->size < BBFS_MAX_WRITE ? in->size : BBFS_MAX_WRITE;
    xattr_reply(fs, h, in->size, listxattr(proc, size ? (char *)fs->out : NULL, size));
}

static void op_removexattr(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                           const char *arg, const char *end)
{
    const char *name = take_name(&arg, end);
    if (!name) {
        reply_err(fs, h, -EINVAL);
        return;
    }
    log_msg("    name=\"%s\"", name);
    if (is_symlink(n)) {
        reply_err(fs, h, -ENODATA);
        return;
    }
    char proc[64];
    PROC_FD(proc, n->fd);
    reply_err(fs, h, removexattr(proc, name) < 0 ? -errno : 0);
}

static void op_interrupt(struct fs *fs, const struct fuse_in_header *h, struct node *n,
                         const char *arg, const char *end)
{
    /* We handle requests one at a time and none of them block for long, so
     * by the time we read an INTERRUPT its target has already been answered. */
    (void)fs, (void)h, (void)n, (void)arg, (void)end;
}

/* ---- dispatch ----------------------------------------------------------- */

struct op {
    const char *name;
    handler_fn *fn;
    int needs_node; /* 0: nodeid is ignored (INIT, FORGET-batch, ...) */
};

static const struct op ops[] = {
    [FUSE_LOOKUP] = { "LOOKUP", op_lookup, 1 },
    [FUSE_FORGET] = { "FORGET", op_forget, 0 },
    [FUSE_GETATTR] = { "GETATTR", op_getattr, 1 },
    [FUSE_SETATTR] = { "SETATTR", op_setattr, 1 },
    [FUSE_READLINK] = { "READLINK", op_readlink, 1 },
    [FUSE_SYMLINK] = { "SYMLINK", op_symlink, 1 },
    [FUSE_MKNOD] = { "MKNOD", op_mknod, 1 },
    [FUSE_MKDIR] = { "MKDIR", op_mkdir, 1 },
    [FUSE_UNLINK] = { "UNLINK", op_unlink, 1 },
    [FUSE_RMDIR] = { "RMDIR", op_rmdir, 1 },
    [FUSE_RENAME] = { "RENAME", op_rename, 1 },
    [FUSE_LINK] = { "LINK", op_link, 1 },
    [FUSE_OPEN] = { "OPEN", op_open, 1 },
    [FUSE_READ] = { "READ", op_read, 1 },
    [FUSE_WRITE] = { "WRITE", op_write, 1 },
    [FUSE_STATFS] = { "STATFS", op_statfs, 1 },
    [FUSE_RELEASE] = { "RELEASE", op_release, 1 },
    [FUSE_FSYNC] = { "FSYNC", op_fsync, 1 },
    [FUSE_SETXATTR] = { "SETXATTR", op_setxattr, 1 },
    [FUSE_GETXATTR] = { "GETXATTR", op_getxattr, 1 },
    [FUSE_LISTXATTR] = { "LISTXATTR", op_listxattr, 1 },
    [FUSE_REMOVEXATTR] = { "REMOVEXATTR", op_removexattr, 1 },
    [FUSE_FLUSH] = { "FLUSH", op_flush, 1 },
    [FUSE_INIT] = { "INIT", op_init, 0 },
    [FUSE_OPENDIR] = { "OPENDIR", op_opendir, 1 },
    [FUSE_READDIR] = { "READDIR", op_readdir, 1 },
    [FUSE_RELEASEDIR] = { "RELEASEDIR", op_releasedir, 1 },
    [FUSE_FSYNCDIR] = { "FSYNCDIR", op_fsync, 1 },
    [FUSE_ACCESS] = { "ACCESS", op_access, 1 },
    [FUSE_CREATE] = { "CREATE", op_create, 1 },
    [FUSE_INTERRUPT] = { "INTERRUPT", op_interrupt, 0 },
    [FUSE_DESTROY] = { "DESTROY", op_destroy, 0 },
    [FUSE_BATCH_FORGET] = { "BATCH_FORGET", op_batch_forget, 0 },
    [FUSE_RENAME2] = { "RENAME2", op_rename2, 1 },
};

#define NOPS (sizeof ops / sizeof ops[0])

const char *fs_opname(uint32_t opcode)
{
    return opcode < NOPS && ops[opcode].name ? ops[opcode].name : NULL;
}

void fs_dispatch(struct fs *fs, size_t n)
{
    const struct fuse_in_header *h = (const void *)fs->in;
    if (n < sizeof *h || h->len != n) {
        log_msg("short or inconsistent request (%zu bytes), dropped", n);
        return;
    }
    const char *arg = (const char *)(h + 1);
    const char *end = (const char *)fs->in + n;
    const struct op *op = h->opcode < NOPS && ops[h->opcode].fn ? &ops[h->opcode] : NULL;

    if (!op) {
        /* ENOSYS makes the kernel stop sending this opcode (or fall back to
         * a generic implementation, e.g. local locks for GETLK/SETLK). */
        log_msg("[%llu] opcode %u (unsupported) -> ENOSYS", (unsigned long long)h->unique,
                h->opcode);
        reply_err(fs, h, -ENOSYS);
        return;
    }
    if (!fs->initialized && h->opcode != FUSE_INIT) {
        reply_err(fs, h, -EIO);
        return;
    }
    struct node *node = NULL;
    char path[PATH_MAX];
    if (op->needs_node) {
        node = nodes_get(&fs->nodes, h->nodeid);
        if (!node) {
            log_msg("[%llu] %s on unknown node %llu", (unsigned long long)h->unique, op->name,
                    (unsigned long long)h->nodeid);
            reply_err(fs, h, -ESTALE);
            return;
        }
        log_msg("[%llu] %s %s (uid %u pid %u)", (unsigned long long)h->unique, op->name,
                log_node_path(node, path, sizeof path), h->uid, h->pid);
    } else {
        log_msg("[%llu] %s node %llu", (unsigned long long)h->unique, op->name,
                (unsigned long long)h->nodeid);
    }
    op->fn(fs, h, node, arg, end);
}
