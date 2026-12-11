/* bbfs.c - a pass-through filesystem that logs every request it gets.
 *
 * Each handler gets the raw request, does the same thing to the real file
 * under the root directory, and sends back one reply. The log line for a
 * request is built up as it goes: the opcode and node first, then the
 * arguments, then the result.
 */
#define _GNU_SOURCE
#include "bbfs.h"

#include <dirent.h>
#include <stddef.h>
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <linux/fuse.h>
#include <stdarg.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <sys/statvfs.h>
#include <sys/xattr.h>
#include <unistd.h>

#define MIN_MINOR 12  /* oldest protocol whose struct layouts we use as-is */

struct handle {
    int used;
    int fd;          /* open file, or the directory's fd */
    DIR *dir;        /* directories only */
    off_t dirpos;    /* telldir cookie we expect the next READDIR to ask for */
    struct dirent *pending; /* entry read but not sent: it didn't fit last time */
};

struct req {
    const struct fuse_in_header *h;
    const char *p;   /* the unread part of the request body */
    size_t left;
};

/* ---------------------------------------------------------------- logging */

static void lputs_(struct bbfs *fs, const char *s, size_t n) {
    size_t room = sizeof fs->line - 1 - fs->linelen;
    if (n > room)
        n = room;
    memcpy(fs->line + fs->linelen, s, n);
    fs->linelen += n;
    fs->line[fs->linelen] = '\0';
}

__attribute__((format(printf, 2, 3)))
static void lprintf(struct bbfs *fs, const char *fmt, ...) {
    if (!fs->log)
        return;
    char tmp[1024];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(tmp, sizeof tmp, fmt, ap);
    va_end(ap);
    if (n > 0)
        lputs_(fs, tmp, (size_t)n < sizeof tmp ? (size_t)n : sizeof tmp - 1);
}

/* Log a name the caller chose, with anything unprintable escaped, so a file
 * called "a\nb" can't forge a second log line. */
static void lname(struct bbfs *fs, const char *label, const char *s) {
    if (!fs->log)
        return;
    lprintf(fs, " %s=\"", label);
    for (const unsigned char *c = (const unsigned char *)s; *c; c++) {
        if (*c == '"' || *c == '\\')
            lprintf(fs, "\\%c", *c);
        else if (*c < 0x20 || *c == 0x7f)
            lprintf(fs, "\\x%02x", *c);
        else
            lputs_(fs, (const char *)c, 1);
    }
    lputs_(fs, "\"", 1);
}

static void lflush(struct bbfs *fs) {
    if (fs->log && fs->linelen) {
        fprintf(fs->log, "%s\n", fs->line);
        fflush(fs->log);
    }
    fs->linelen = 0;
    fs->line[0] = '\0';
}

/* The path of a node, for the log only. The kernel's /proc link always shows
 * where the file is now, so renames need no bookkeeping. */
static void lpath(struct bbfs *fs, const char *label, struct node *n) {
    if (!fs->log || !n)
        return;
    char proc[64], buf[PATH_MAX];
    snprintf(proc, sizeof proc, "/proc/self/fd/%d", n->fd);
    ssize_t len = readlink(proc, buf, sizeof buf - 1);
    if (len < 0) {
        lprintf(fs, " %s=?", label);
        return;
    }
    buf[len] = '\0';
    size_t rl = strlen(fs->root);
    const char *shown = buf;
    if (strncmp(buf, fs->root, rl) == 0 && (buf[rl] == '\0' || buf[rl] == '/'))
        shown = buf[rl] ? buf + rl : "/";
    lname(fs, label, shown);
}

/* ---------------------------------------------------------------- request parsing */

static const void *take(struct req *r, size_t n) {
    if (r->left < n)
        return NULL;
    const void *p = r->p;
    r->p += n;
    r->left -= n;
    return p;
}

/* A NUL-terminated string that must end inside the request. */
static const char *take_str(struct req *r) {
    const char *end = memchr(r->p, '\0', r->left);
    if (!end)
        return NULL;
    return take(r, (size_t)(end - r->p) + 1);
}

/* A single path component. The kernel resolves "." and ".." itself and never
 * sends a "/", but a name that could walk out of the root is refused anyway. */
static const char *take_name(struct req *r) {
    const char *s = take_str(r);
    if (!s || !*s || strchr(s, '/') || !strcmp(s, ".") || !strcmp(s, ".."))
        return NULL;
    return s;
}

/* ---------------------------------------------------------------- replies */

static const char *errname(int e) {
    switch (e) {
    case EPERM: return "EPERM";
    case ENOENT: return "ENOENT";
    case EIO: return "EIO";
    case EBADF: return "EBADF";
    case EACCES: return "EACCES";
    case EEXIST: return "EEXIST";
    case EXDEV: return "EXDEV";
    case ENOTDIR: return "ENOTDIR";
    case EISDIR: return "EISDIR";
    case EINVAL: return "EINVAL";
    case ENOSPC: return "ENOSPC";
    case ENOSYS: return "ENOSYS";
    case ENOTEMPTY: return "ENOTEMPTY";
    case ELOOP: return "ELOOP";
    case ENAMETOOLONG: return "ENAMETOOLONG";
    case ENODATA: return "ENODATA";
    case ERANGE: return "ERANGE";
    case EOPNOTSUPP: return "EOPNOTSUPP";
    case EPROTO: return "EPROTO";
    case ESTALE: return "ESTALE";
    case EMFILE: return "EMFILE";
    case ENOMEM: return "ENOMEM";
    default: {
        static char buf[16];
        snprintf(buf, sizeof buf, "errno %d", e);
        return buf;
    }
    }
}

/* Send one reply. err is a positive errno or 0. Two payload pieces so a
 * header struct and a data buffer go out in a single writev. */
static ssize_t reply(struct bbfs *fs, struct req *r, int err,
                     const void *a, size_t alen, const void *b, size_t blen) {
    struct fuse_out_header out = {
        .len = (uint32_t)(sizeof out + alen + blen),
        .error = -err,
        .unique = r->h->unique,
    };
    struct iovec iov[3] = {{&out, sizeof out}};
    int n = 1;
    if (alen)
        iov[n++] = (struct iovec){(void *)a, alen};
    if (blen)
        iov[n++] = (struct iovec){(void *)b, blen};
    if (err)
        lprintf(fs, " -> %s", errname(err));
    lflush(fs);
    return fs->send(fs, iov, n);
}

static void reply_err(struct bbfs *fs, struct req *r, int err) {
    reply(fs, r, err, NULL, 0, NULL, 0);
}

static void reply_ok(struct bbfs *fs, struct req *r) {
    lprintf(fs, " -> 0");
    reply(fs, r, 0, NULL, 0, NULL, 0);
}

static void timeout_split(double t, uint64_t *sec, uint32_t *nsec) {
    if (t < 0)
        t = 0;
    *sec = (uint64_t)t;
    *nsec = (uint32_t)((t - (double)*sec) * 1e9);
}

static void fill_attr(struct fuse_attr *a, const struct stat *st) {
    memset(a, 0, sizeof *a);
    a->ino = st->st_ino;
    a->size = (uint64_t)st->st_size;
    a->blocks = (uint64_t)st->st_blocks;
    a->atime = (uint64_t)st->st_atim.tv_sec;
    a->atimensec = (uint32_t)st->st_atim.tv_nsec;
    a->mtime = (uint64_t)st->st_mtim.tv_sec;
    a->mtimensec = (uint32_t)st->st_mtim.tv_nsec;
    a->ctime = (uint64_t)st->st_ctim.tv_sec;
    a->ctimensec = (uint32_t)st->st_ctim.tv_nsec;
    a->mode = st->st_mode;
    a->nlink = (uint32_t)st->st_nlink;
    a->uid = st->st_uid;
    a->gid = st->st_gid;
    a->rdev = (uint32_t)st->st_rdev;
    a->blksize = (uint32_t)st->st_blksize;
}

static void reply_attr(struct bbfs *fs, struct req *r, const struct stat *st) {
    struct fuse_attr_out out = {0};
    timeout_split(fs->timeout, &out.attr_valid, &out.attr_valid_nsec);
    fill_attr(&out.attr, st);
    lprintf(fs, " -> mode=0%o size=%lld", st->st_mode, (long long)st->st_size);
    reply(fs, r, 0, &out, sizeof out, NULL, 0);
}

static void fill_entry(struct bbfs *fs, struct fuse_entry_out *e, struct node *n,
                       const struct stat *st) {
    memset(e, 0, sizeof *e);
    e->nodeid = n->nodeid;
    e->generation = 0; /* node ids are never reused, so one generation is enough */
    timeout_split(fs->timeout, &e->entry_valid, &e->entry_valid_nsec);
    timeout_split(fs->timeout, &e->attr_valid, &e->attr_valid_nsec);
    fill_attr(&e->attr, st);
}

/* Reply with a new reference to a node. If the kernel throws the reply away
 * (the request was interrupted, so the write fails with ENOENT) it never
 * counted that reference and will never FORGET it, so we take it back. */
static void reply_entry_extra(struct bbfs *fs, struct req *r, struct node *n,
                              const struct stat *st, const void *extra, size_t extralen) {
    struct fuse_entry_out e;
    fill_entry(fs, &e, n, st);
    lprintf(fs, " -> node=%llu mode=0%o", (unsigned long long)n->nodeid, st->st_mode);
    if (reply(fs, r, 0, &e, sizeof e, extra, extralen) < 0 && errno == ENOENT)
        nodes_forget(&fs->nodes, n->nodeid, 1);
}

static void reply_entry(struct bbfs *fs, struct req *r, struct node *n, const struct stat *st) {
    reply_entry_extra(fs, r, n, st, NULL, 0);
}

ssize_t bbfs_send_dev(struct bbfs *fs, const struct iovec *iov, int iovcnt) {
    return writev(fs->devfd, iov, iovcnt);
}

/* ---------------------------------------------------------------- helpers */

static int stat_fd(int fd, struct stat *st) {
    return fstatat(fd, "", st, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW);
}

static void proc_path(char *buf, size_t n, int fd) {
    snprintf(buf, n, "/proc/self/fd/%d", fd);
}

/* Find (or make) the node for parent/name. On success returns 0 and fills
 * *out and *st; the node's lookup count has gone up by one. */
static int do_lookup(struct bbfs *fs, struct node *parent, const char *name,
                     struct node **out, struct stat *st) {
    int fd = openat(parent->fd, name, O_PATH | O_NOFOLLOW | O_CLOEXEC);
    if (fd < 0)
        return errno;
    if (stat_fd(fd, st) < 0) {
        int e = errno;
        close(fd);
        return e;
    }
    struct node *n = nodes_ref(&fs->nodes, &fd, st->st_dev, st->st_ino);
    if (!n) {
        close(fd);
        return ENOMEM;
    }
    n->type = st->st_mode & S_IFMT;
    *out = n;
    return 0;
}

/* When the daemon runs as root, new files would belong to root. Hand them
 * to the user who made them, the way a normal filesystem would. Leave the
 * group alone in a setgid directory: there the new file takes the
 * directory's group. */
static void give_to_caller(struct bbfs *fs, struct req *r, struct node *parent, const char *name) {
    if (!fs->chown_new)
        return;
    struct stat pst;
    gid_t gid = r->h->gid;
    if (stat_fd(parent->fd, &pst) == 0 && (pst.st_mode & S_ISGID))
        gid = (gid_t)-1;
    if (fchownat(parent->fd, name, r->h->uid, gid, AT_SYMLINK_NOFOLLOW) < 0)
        lprintf(fs, " (chown failed: %s)", errname(errno));
}

static uint64_t handle_new(struct bbfs *fs, int fd, DIR *dir) {
    size_t i;
    for (i = 0; i < fs->nhandles; i++)
        if (!fs->handles[i].used)
            break;
    if (i == fs->nhandles) {
        size_t n = fs->nhandles ? fs->nhandles * 2 : 16;
        struct handle *h = realloc(fs->handles, n * sizeof *h);
        if (!h)
            return 0;
        memset(h + fs->nhandles, 0, (n - fs->nhandles) * sizeof *h);
        fs->handles = h;
        fs->nhandles = n;
    }
    fs->handles[i] = (struct handle){.used = 1, .fd = fd, .dir = dir};
    return i + 1;
}

/* fh values come from us, but check them: a bad one must not become a stray fd. */
static struct handle *handle_get(struct bbfs *fs, uint64_t fh, int want_dir) {
    if (fh == 0 || fh > fs->nhandles)
        return NULL;
    struct handle *h = &fs->handles[fh - 1];
    if (!h->used || (want_dir ? !h->dir : !!h->dir))
        return NULL;
    return h;
}

static void handle_free(struct handle *h) {
    if (h->dir)
        closedir(h->dir);
    else
        close(h->fd);
    free(h->pending);
    memset(h, 0, sizeof *h);
}

size_t bbfs_add_dirent(char *buf, size_t room, uint64_t ino, uint64_t off,
                       uint32_t type, const char *name, size_t namelen) {
    size_t need = FUSE_DIRENT_ALIGN(FUSE_NAME_OFFSET + namelen);
    if (need > room)
        return 0;
    struct fuse_dirent d = {.ino = ino, .off = off, .namelen = (uint32_t)namelen, .type = type};
    memcpy(buf, &d, FUSE_NAME_OFFSET);
    memcpy(buf + FUSE_NAME_OFFSET, name, namelen);
    memset(buf + FUSE_NAME_OFFSET + namelen, 0, need - FUSE_NAME_OFFSET - namelen);
    return need;
}

/* ---------------------------------------------------------------- operations */

static void op_init(struct bbfs *fs, struct req *r) {
    /* Older kernels send only the first four fields, so don't ask for more. */
    const struct {
        uint32_t major, minor, max_readahead, flags;
    } *in = take(r, 16);
    if (!in)
        return reply_err(fs, r, EINVAL);
    lprintf(fs, " kernel=%u.%u flags=0x%x", in->major, in->minor, in->flags);

    struct fuse_init_out out = {.major = FUSE_KERNEL_VERSION};
    if (in->major > FUSE_KERNEL_VERSION) {
        /* Say which major we speak; the kernel sends INIT again with it. */
        lprintf(fs, " -> asking for major %u", FUSE_KERNEL_VERSION);
        reply(fs, r, 0, &out, FUSE_COMPAT_INIT_OUT_SIZE, NULL, 0);
        return;
    }
    if (in->major < FUSE_KERNEL_VERSION || in->minor < MIN_MINOR)
        return reply_err(fs, r, EPROTO);

    fs->proto_minor = in->minor < FUSE_KERNEL_MINOR_VERSION ? in->minor : FUSE_KERNEL_MINOR_VERSION;
    out.minor = fs->proto_minor;
    out.max_readahead = in->max_readahead;
    /* Only ask for features the kernel offered. BIG_WRITES lets old kernels
     * send writes larger than a page; MAX_PAGES lets us set max_pages. */
    out.flags = in->flags & (FUSE_ASYNC_READ | FUSE_BIG_WRITES | FUSE_MAX_PAGES);
    out.max_background = 16;
    out.congestion_threshold = 12;
    out.max_write = BBFS_MAX_WRITE;
    out.time_gran = 1;
    out.max_pages = BBFS_MAX_WRITE / 4096;
    fs->initialized = 1;
    lprintf(fs, " -> %u.%u max_write=%u", out.major, out.minor, out.max_write);
    size_t size = fs->proto_minor >= 23 ? sizeof out : FUSE_COMPAT_22_INIT_OUT_SIZE;
    reply(fs, r, 0, &out, size, NULL, 0);
}

static void op_lookup(struct bbfs *fs, struct req *r, struct node *n) {
    const char *name = take_name(r);
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    struct node *child;
    struct stat st;
    int e = do_lookup(fs, n, name, &child, &st);
    if (e)
        return reply_err(fs, r, e);
    reply_entry(fs, r, child, &st);
}

static void op_forget(struct bbfs *fs, struct req *r) {
    const struct fuse_forget_in *in = take(r, sizeof *in);
    if (in) {
        int freed = nodes_forget(&fs->nodes, r->h->nodeid, in->nlookup);
        lprintf(fs, " node=%llu nlookup=%llu%s", (unsigned long long)r->h->nodeid,
                (unsigned long long)in->nlookup, freed ? " (freed)" : "");
    }
    lflush(fs); /* FORGET never gets a reply */
}

static void op_batch_forget(struct bbfs *fs, struct req *r) {
    const struct fuse_batch_forget_in *in = take(r, sizeof *in);
    unsigned freed = 0, count = 0;
    if (in) {
        for (uint32_t i = 0; i < in->count; i++) {
            const struct fuse_forget_one *one = take(r, sizeof *one);
            if (!one)
                break;
            freed += (unsigned)nodes_forget(&fs->nodes, one->nodeid, one->nlookup);
            count++;
        }
    }
    lprintf(fs, " count=%u freed=%u", count, freed);
    lflush(fs);
}

static void op_getattr(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_getattr_in *in = take(r, sizeof *in);
    struct stat st;
    int rc;
    struct handle *h = in && (in->getattr_flags & FUSE_GETATTR_FH) ? handle_get(fs, in->fh, 0) : NULL;
    rc = h ? fstat(h->fd, &st) : stat_fd(n->fd, &st);
    if (rc < 0)
        return reply_err(fs, r, errno);
    reply_attr(fs, r, &st);
}

static void op_setattr(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_setattr_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    struct handle *h = (in->valid & FATTR_FH) ? handle_get(fs, in->fh, 0) : NULL;
    char proc[64];
    proc_path(proc, sizeof proc, n->fd);
    int is_link = n->type == S_IFLNK;

    if (in->valid & FATTR_MODE) {
        lprintf(fs, " mode=0%o", in->mode);
        int rc = h ? fchmod(h->fd, in->mode) : is_link ? (errno = EOPNOTSUPP, -1) : chmod(proc, in->mode);
        if (rc < 0)
            return reply_err(fs, r, errno);
    }
    if (in->valid & (FATTR_UID | FATTR_GID)) {
        uid_t uid = (in->valid & FATTR_UID) ? in->uid : (uid_t)-1;
        gid_t gid = (in->valid & FATTR_GID) ? in->gid : (gid_t)-1;
        lprintf(fs, " uid=%d gid=%d", (int)uid, (int)gid);
        if (fchownat(n->fd, "", uid, gid, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW) < 0)
            return reply_err(fs, r, errno);
    }
    if (in->valid & FATTR_SIZE) {
        lprintf(fs, " size=%llu", (unsigned long long)in->size);
        int rc = h ? ftruncate(h->fd, (off_t)in->size) : truncate(proc, (off_t)in->size);
        if (rc < 0)
            return reply_err(fs, r, errno);
    }
    if (in->valid & (FATTR_ATIME | FATTR_MTIME)) {
        struct timespec ts[2] = {{0, UTIME_OMIT}, {0, UTIME_OMIT}};
        if (in->valid & FATTR_ATIME)
            ts[0] = (in->valid & FATTR_ATIME_NOW) ? (struct timespec){0, UTIME_NOW}
                                                   : (struct timespec){(time_t)in->atime, in->atimensec};
        if (in->valid & FATTR_MTIME)
            ts[1] = (in->valid & FATTR_MTIME_NOW) ? (struct timespec){0, UTIME_NOW}
                                                   : (struct timespec){(time_t)in->mtime, in->mtimensec};
        lprintf(fs, " times");
        int rc;
        if (h)
            rc = futimens(h->fd, ts);
        else if (is_link) /* the symlink itself, not what it points at */
            rc = utimensat(n->fd, "", ts, AT_EMPTY_PATH | AT_SYMLINK_NOFOLLOW);
        else
            rc = utimensat(AT_FDCWD, proc, ts, 0);
        if (rc < 0)
            return reply_err(fs, r, errno);
    }
    struct stat st;
    if ((h ? fstat(h->fd, &st) : stat_fd(n->fd, &st)) < 0)
        return reply_err(fs, r, errno);
    reply_attr(fs, r, &st);
}

static void op_readlink(struct bbfs *fs, struct req *r, struct node *n) {
    char buf[PATH_MAX];
    ssize_t len = readlinkat(n->fd, "", buf, sizeof buf);
    if (len < 0)
        return reply_err(fs, r, errno);
    if ((size_t)len == sizeof buf)
        return reply_err(fs, r, ENAMETOOLONG);
    buf[len] = '\0';
    lname(fs, "->", buf);
    reply(fs, r, 0, buf, (size_t)len, NULL, 0);
}

/* After mknod/mkdir/symlink: chown, then look the new name up for the reply. */
static void finish_create(struct bbfs *fs, struct req *r, struct node *parent, const char *name) {
    give_to_caller(fs, r, parent, name);
    struct node *child;
    struct stat st;
    int e = do_lookup(fs, parent, name, &child, &st);
    if (e)
        return reply_err(fs, r, e);
    reply_entry(fs, r, child, &st);
}

static void op_mknod(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_mknod_in *in = take(r, sizeof *in);
    const char *name = in ? take_name(r) : NULL;
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    lprintf(fs, " mode=0%o", in->mode);
    if (mknodat(n->fd, name, in->mode, in->rdev) < 0)
        return reply_err(fs, r, errno);
    finish_create(fs, r, n, name);
}

static void op_mkdir(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_mkdir_in *in = take(r, sizeof *in);
    const char *name = in ? take_name(r) : NULL;
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    lprintf(fs, " mode=0%o", in->mode);
    if (mkdirat(n->fd, name, in->mode) < 0)
        return reply_err(fs, r, errno);
    finish_create(fs, r, n, name);
}

static void op_symlink(struct bbfs *fs, struct req *r, struct node *n) {
    const char *name = take_name(r);
    const char *target = name ? take_str(r) : NULL; /* any string, not a component */
    if (!target)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    lname(fs, "target", target);
    if (symlinkat(target, n->fd, name) < 0)
        return reply_err(fs, r, errno);
    finish_create(fs, r, n, name);
}

static void op_unlink(struct bbfs *fs, struct req *r, struct node *n, int dir) {
    const char *name = take_name(r);
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    /* The node (if the kernel still holds one) keeps its O_PATH fd, so a file
     * that is unlinked while open stays readable, just like on disk. */
    if (unlinkat(n->fd, name, dir ? AT_REMOVEDIR : 0) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

static void op_rename(struct bbfs *fs, struct req *r, struct node *n, int v2) {
    uint64_t newdir;
    uint32_t flags = 0;
    if (v2) {
        const struct fuse_rename2_in *in = take(r, sizeof *in);
        if (!in)
            return reply_err(fs, r, EINVAL);
        newdir = in->newdir;
        flags = in->flags;
    } else {
        const struct fuse_rename_in *in = take(r, sizeof *in);
        if (!in)
            return reply_err(fs, r, EINVAL);
        newdir = in->newdir;
    }
    const char *oldname = take_name(r);
    const char *newname = oldname ? take_name(r) : NULL;
    struct node *np = nodes_get(&fs->nodes, newdir);
    if (!newname)
        return reply_err(fs, r, EINVAL);
    if (!np)
        return reply_err(fs, r, ESTALE);
    lname(fs, "from", oldname);
    lpath(fs, "todir", np);
    lname(fs, "to", newname);
    if (flags)
        lprintf(fs, " flags=0x%x", flags);
    if (renameat2(n->fd, oldname, np->fd, newname, flags) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

static void op_link(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_link_in *in = take(r, sizeof *in);
    const char *name = in ? take_name(r) : NULL;
    if (!name)
        return reply_err(fs, r, EINVAL);
    struct node *old = nodes_get(&fs->nodes, in->oldnodeid);
    if (!old)
        return reply_err(fs, r, ESTALE);
    lpath(fs, "old", old);
    lname(fs, "name", name);
    /* linkat(fd, "", ..., AT_EMPTY_PATH) needs CAP_DAC_READ_SEARCH. Going
     * through the /proc link with AT_SYMLINK_FOLLOW works for anyone. */
    char proc[64];
    proc_path(proc, sizeof proc, old->fd);
    if (linkat(AT_FDCWD, proc, n->fd, name, AT_SYMLINK_FOLLOW) < 0)
        return reply_err(fs, r, errno);
    struct node *child;
    struct stat st;
    int e = do_lookup(fs, n, name, &child, &st);
    if (e)
        return reply_err(fs, r, e);
    reply_entry(fs, r, child, &st);
}

static const char *accmode(int flags) {
    switch (flags & O_ACCMODE) {
    case O_RDONLY: return "r";
    case O_WRONLY: return "w";
    default: return "rw";
    }
}

static void op_open(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_open_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    lprintf(fs, " flags=%s%s%s", accmode((int)in->flags),
            (in->flags & O_APPEND) ? "|append" : "", (in->flags & O_TRUNC) ? "|trunc" : "");
    /* An O_PATH fd can't be read. Reopen it through /proc to get a real one.
     * O_NOFOLLOW would refuse the /proc link itself, so it is dropped. */
    char proc[64];
    proc_path(proc, sizeof proc, n->fd);
    int fd = open(proc, (int)(in->flags & ~(unsigned)(O_CREAT | O_EXCL | O_NOCTTY | O_NOFOLLOW)) | O_CLOEXEC);
    if (fd < 0)
        return reply_err(fs, r, errno);
    uint64_t fh = handle_new(fs, fd, NULL);
    if (!fh) {
        close(fd);
        return reply_err(fs, r, ENOMEM);
    }
    struct fuse_open_out out = {.fh = fh};
    lprintf(fs, " -> fh=%llu", (unsigned long long)fh);
    reply(fs, r, 0, &out, sizeof out, NULL, 0);
}

static void op_create(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_create_in *in = take(r, sizeof *in);
    const char *name = in ? take_name(r) : NULL;
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    lprintf(fs, " flags=%s%s mode=0%o", accmode((int)in->flags),
            (in->flags & O_EXCL) ? "|excl" : "", in->mode);
    int fd = openat(n->fd, name, (int)in->flags | O_CREAT | O_NOFOLLOW | O_CLOEXEC, in->mode);
    if (fd < 0)
        return reply_err(fs, r, errno);
    give_to_caller(fs, r, n, name);
    struct node *child;
    struct stat st;
    int e = do_lookup(fs, n, name, &child, &st);
    if (e) {
        close(fd);
        return reply_err(fs, r, e);
    }
    uint64_t fh = handle_new(fs, fd, NULL);
    if (!fh) {
        close(fd);
        nodes_forget(&fs->nodes, child->nodeid, 1);
        return reply_err(fs, r, ENOMEM);
    }
    struct fuse_open_out out = {.fh = fh};
    lprintf(fs, " fh=%llu", (unsigned long long)fh);
    reply_entry_extra(fs, r, child, &st, &out, sizeof out);
}

static void op_read(struct bbfs *fs, struct req *r) {
    static char buf[BBFS_MAX_WRITE];
    const struct fuse_read_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    struct handle *h = handle_get(fs, in->fh, 0);
    if (!h)
        return reply_err(fs, r, EBADF);
    size_t size = in->size < sizeof buf ? in->size : sizeof buf;
    lprintf(fs, " fh=%llu off=%llu size=%u", (unsigned long long)in->fh,
            (unsigned long long)in->offset, in->size);
    ssize_t got = pread(h->fd, buf, size, (off_t)in->offset);
    if (got < 0)
        return reply_err(fs, r, errno);
    lprintf(fs, " -> %zd bytes", got);
    reply(fs, r, 0, buf, (size_t)got, NULL, 0);
}

static void op_write(struct bbfs *fs, struct req *r) {
    const struct fuse_write_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    const void *data = take(r, in->size);
    if (!data)
        return reply_err(fs, r, EINVAL);
    struct handle *h = handle_get(fs, in->fh, 0);
    if (!h)
        return reply_err(fs, r, EBADF);
    lprintf(fs, " fh=%llu off=%llu size=%u", (unsigned long long)in->fh,
            (unsigned long long)in->offset, in->size);
    /* A short write is fine: the reply says how much went through. */
    ssize_t put = pwrite(h->fd, data, in->size, (off_t)in->offset);
    if (put < 0)
        return reply_err(fs, r, errno);
    struct fuse_write_out out = {.size = (uint32_t)put};
    lprintf(fs, " -> %zd bytes", put);
    reply(fs, r, 0, &out, sizeof out, NULL, 0);
}

static void op_statfs(struct bbfs *fs, struct req *r, struct node *n) {
    struct statvfs sv;
    if (fstatvfs(n->fd, &sv) < 0)
        return reply_err(fs, r, errno);
    struct fuse_statfs_out out = {0};
    out.st.blocks = sv.f_blocks;
    out.st.bfree = sv.f_bfree;
    out.st.bavail = sv.f_bavail;
    out.st.files = sv.f_files;
    out.st.ffree = sv.f_ffree;
    out.st.bsize = (uint32_t)sv.f_bsize;
    out.st.frsize = (uint32_t)sv.f_frsize;
    out.st.namelen = (uint32_t)sv.f_namemax;
    lprintf(fs, " -> blocks=%llu bfree=%llu", (unsigned long long)sv.f_blocks,
            (unsigned long long)sv.f_bfree);
    reply(fs, r, 0, &out, sizeof out, NULL, 0);
}

static void op_release(struct bbfs *fs, struct req *r, int dir) {
    const struct fuse_release_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    lprintf(fs, " fh=%llu", (unsigned long long)in->fh);
    struct handle *h = handle_get(fs, in->fh, dir);
    if (!h)
        return reply_err(fs, r, EBADF);
    handle_free(h);
    reply_ok(fs, r);
}

static void op_flush(struct bbfs *fs, struct req *r) {
    const struct fuse_flush_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    struct handle *h = handle_get(fs, in->fh, 0);
    if (!h)
        return reply_err(fs, r, EBADF);
    lprintf(fs, " fh=%llu", (unsigned long long)in->fh);
    /* FLUSH comes on every close() of a descriptor (there can be several per
     * open, after dup or fork). Closing a duplicate does what close() does on
     * the real file, such as dropping POSIX locks and reporting write errors
     * on network filesystems, without giving up our handle. */
    int dup_fd = dup(h->fd);
    if (dup_fd < 0 || close(dup_fd) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

static void op_fsync(struct bbfs *fs, struct req *r, int dir) {
    const struct fuse_fsync_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    struct handle *h = handle_get(fs, in->fh, dir);
    if (!h)
        return reply_err(fs, r, EBADF);
    int datasync = in->fsync_flags & 1;
    lprintf(fs, " fh=%llu%s", (unsigned long long)in->fh, datasync ? " datasync" : "");
    int fd = dir ? dirfd(h->dir) : h->fd;
    if ((datasync ? fdatasync(fd) : fsync(fd)) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

static void op_opendir(struct bbfs *fs, struct req *r, struct node *n) {
    int fd = openat(n->fd, ".", O_RDONLY | O_DIRECTORY | O_CLOEXEC);
    if (fd < 0)
        return reply_err(fs, r, errno);
    DIR *dir = fdopendir(fd);
    if (!dir) {
        int e = errno;
        close(fd);
        return reply_err(fs, r, e);
    }
    uint64_t fh = handle_new(fs, fd, dir);
    if (!fh) {
        closedir(dir);
        return reply_err(fs, r, ENOMEM);
    }
    struct fuse_open_out out = {.fh = fh};
    lprintf(fs, " -> fh=%llu", (unsigned long long)fh);
    reply(fs, r, 0, &out, sizeof out, NULL, 0);
}

/* READDIR asks for "entries from offset X, up to N bytes". The offsets we
 * hand out are the directory's own telldir cookies (d_off), so seeking back
 * to any of them works even if the kernel restarts part way through. */
static void op_readdir(struct bbfs *fs, struct req *r) {
    static char buf[BBFS_MAX_WRITE];
    const struct fuse_read_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    struct handle *h = handle_get(fs, in->fh, 1);
    if (!h)
        return reply_err(fs, r, EBADF);
    lprintf(fs, " fh=%llu off=%llu", (unsigned long long)in->fh, (unsigned long long)in->offset);

    if ((off_t)in->offset != h->dirpos) {
        if (in->offset == 0)
            rewinddir(h->dir);
        else
            seekdir(h->dir, (long)in->offset);
        free(h->pending);
        h->pending = NULL;
        h->dirpos = (off_t)in->offset;
    }
    size_t room = in->size < sizeof buf ? in->size : sizeof buf;
    size_t used = 0;
    unsigned count = 0;
    for (;;) {
        struct dirent *d = h->pending; /* a malloc'd copy, or NULL */
        int owned = d != NULL;
        h->pending = NULL;
        if (!d) {
            errno = 0;
            d = readdir(h->dir);
            if (!d) {
                if (errno && used == 0)
                    return reply_err(fs, r, errno);
                break;
            }
        }
        size_t got = bbfs_add_dirent(buf + used, room - used, d->d_ino, (uint64_t)d->d_off,
                                     d->d_type, d->d_name, strlen(d->d_name));
        if (!got) {
            /* Doesn't fit. Keep it for the next call instead of losing it. */
            if (owned) {
                h->pending = d;
            } else {
                size_t sz = offsetof(struct dirent, d_name) + strlen(d->d_name) + 1;
                h->pending = malloc(sz);
                if (h->pending)
                    memcpy(h->pending, d, sz);
                else
                    seekdir(h->dir, h->dirpos); /* re-read it next time */
            }
            break;
        }
        used += got;
        count++;
        h->dirpos = d->d_off;
        if (owned)
            free(d);
    }
    lprintf(fs, " -> %u entries", count);
    reply(fs, r, 0, buf, used, NULL, 0);
}

static void op_access(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_access_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    lprintf(fs, " mask=0%o", in->mask);
    char proc[64];
    proc_path(proc, sizeof proc, n->fd);
    if (n->type != S_IFLNK && faccessat(AT_FDCWD, proc, (int)in->mask, 0) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

/* ---- extended attributes. Symlinks can't carry user xattrs on Linux, and
 * going through the /proc link would reach the target, so they get none. */

static void op_setxattr(struct bbfs *fs, struct req *r, struct node *n) {
    /* Without FUSE_SETXATTR_EXT (we don't ask for it) the header is 8 bytes. */
    const struct fuse_setxattr_in *in = take(r, FUSE_COMPAT_SETXATTR_IN_SIZE);
    const char *name = in ? take_str(r) : NULL;
    const void *value = name ? take(r, in->size) : NULL;
    if (!name || (!value && in->size))
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    lprintf(fs, " size=%u", in->size);
    if (n->type == S_IFLNK)
        return reply_err(fs, r, EPERM);
    char proc[64];
    proc_path(proc, sizeof proc, n->fd);
    if (setxattr(proc, name, value, in->size, (int)in->flags) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

/* getxattr and listxattr share a protocol: size 0 means "how big is it?". */
static void xattr_reply(struct bbfs *fs, struct req *r, uint32_t size, ssize_t (*get)(const char *, const char *, void *, size_t),
                        ssize_t (*list)(const char *, char *, size_t), const char *name, struct node *n) {
    char proc[64];
    proc_path(proc, sizeof proc, n->fd);
    if (n->type == S_IFLNK) {
        if (list && size == 0) {
            struct fuse_getxattr_out out = {.size = 0};
            return (void)reply(fs, r, 0, &out, sizeof out, NULL, 0);
        }
        if (list)
            return (void)reply(fs, r, 0, NULL, 0, NULL, 0);
        return reply_err(fs, r, ENODATA);
    }
    if (size == 0) {
        ssize_t len = list ? list(proc, NULL, 0) : get(proc, name, NULL, 0);
        if (len < 0)
            return reply_err(fs, r, errno);
        struct fuse_getxattr_out out = {.size = (uint32_t)len};
        lprintf(fs, " -> needs %zd", len);
        reply(fs, r, 0, &out, sizeof out, NULL, 0);
        return;
    }
    if (size > 65536)
        size = 65536; /* XATTR_SIZE_MAX */
    char *buf = malloc(size);
    if (!buf)
        return reply_err(fs, r, ENOMEM);
    ssize_t len = list ? list(proc, buf, size) : get(proc, name, buf, size);
    if (len < 0) {
        int e = errno;
        free(buf);
        return reply_err(fs, r, e);
    }
    lprintf(fs, " -> %zd bytes", len);
    reply(fs, r, 0, buf, (size_t)len, NULL, 0);
    free(buf);
}

static void op_getxattr(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_getxattr_in *in = take(r, sizeof *in);
    const char *name = in ? take_str(r) : NULL;
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    lprintf(fs, " size=%u", in->size);
    xattr_reply(fs, r, in->size, getxattr, NULL, name, n);
}

static void op_listxattr(struct bbfs *fs, struct req *r, struct node *n) {
    const struct fuse_getxattr_in *in = take(r, sizeof *in);
    if (!in)
        return reply_err(fs, r, EINVAL);
    lprintf(fs, " size=%u", in->size);
    xattr_reply(fs, r, in->size, NULL, listxattr, NULL, n);
}

static void op_removexattr(struct bbfs *fs, struct req *r, struct node *n) {
    const char *name = take_str(r);
    if (!name)
        return reply_err(fs, r, EINVAL);
    lname(fs, "name", name);
    if (n->type == S_IFLNK)
        return reply_err(fs, r, ENODATA);
    char proc[64];
    proc_path(proc, sizeof proc, n->fd);
    if (removexattr(proc, name) < 0)
        return reply_err(fs, r, errno);
    reply_ok(fs, r);
}

/* ---------------------------------------------------------------- dispatch */

const char *bbfs_opname(uint32_t op) {
    switch (op) {
    case FUSE_LOOKUP: return "LOOKUP";
    case FUSE_FORGET: return "FORGET";
    case FUSE_GETATTR: return "GETATTR";
    case FUSE_SETATTR: return "SETATTR";
    case FUSE_READLINK: return "READLINK";
    case FUSE_SYMLINK: return "SYMLINK";
    case FUSE_MKNOD: return "MKNOD";
    case FUSE_MKDIR: return "MKDIR";
    case FUSE_UNLINK: return "UNLINK";
    case FUSE_RMDIR: return "RMDIR";
    case FUSE_RENAME: return "RENAME";
    case FUSE_LINK: return "LINK";
    case FUSE_OPEN: return "OPEN";
    case FUSE_READ: return "READ";
    case FUSE_WRITE: return "WRITE";
    case FUSE_STATFS: return "STATFS";
    case FUSE_RELEASE: return "RELEASE";
    case FUSE_FSYNC: return "FSYNC";
    case FUSE_SETXATTR: return "SETXATTR";
    case FUSE_GETXATTR: return "GETXATTR";
    case FUSE_LISTXATTR: return "LISTXATTR";
    case FUSE_REMOVEXATTR: return "REMOVEXATTR";
    case FUSE_FLUSH: return "FLUSH";
    case FUSE_INIT: return "INIT";
    case FUSE_OPENDIR: return "OPENDIR";
    case FUSE_READDIR: return "READDIR";
    case FUSE_RELEASEDIR: return "RELEASEDIR";
    case FUSE_FSYNCDIR: return "FSYNCDIR";
    case FUSE_GETLK: return "GETLK";
    case FUSE_SETLK: return "SETLK";
    case FUSE_SETLKW: return "SETLKW";
    case FUSE_ACCESS: return "ACCESS";
    case FUSE_CREATE: return "CREATE";
    case FUSE_INTERRUPT: return "INTERRUPT";
    case FUSE_BMAP: return "BMAP";
    case FUSE_DESTROY: return "DESTROY";
    case FUSE_IOCTL: return "IOCTL";
    case FUSE_POLL: return "POLL";
    case FUSE_BATCH_FORGET: return "BATCH_FORGET";
    case FUSE_FALLOCATE: return "FALLOCATE";
    case FUSE_READDIRPLUS: return "READDIRPLUS";
    case FUSE_RENAME2: return "RENAME2";
    case FUSE_LSEEK: return "LSEEK";
    case FUSE_COPY_FILE_RANGE: return "COPY_FILE_RANGE";
    case FUSE_SYNCFS: return "SYNCFS";
    case FUSE_TMPFILE: return "TMPFILE";
    case FUSE_STATX: return "STATX";
    default: return "UNKNOWN";
    }
}

void bbfs_handle(struct bbfs *fs, const void *buf, size_t len) {
    fs->linelen = 0;
    fs->line[0] = '\0';
    if (len < sizeof(struct fuse_in_header))
        return; /* nothing to reply to: we don't even have a unique id */
    struct fuse_in_header h;
    memcpy(&h, buf, sizeof h);
    if (h.len != len)
        return; /* the kernel never does this; refuse to guess */
    struct req r = {.h = &h, .p = (const char *)buf + sizeof h, .left = len - sizeof h};

    lprintf(fs, "%-12s #%llu pid=%u", bbfs_opname(h.opcode), (unsigned long long)h.unique, h.pid);

    if (h.opcode == FUSE_INIT)
        return op_init(fs, &r);
    if (!fs->initialized)
        return reply_err(fs, &r, EIO);
    if (h.opcode == FUSE_INTERRUPT) {
        /* We answer every request before reading the next, so by the time an
         * INTERRUPT arrives its request is already done. Nothing to do, and
         * INTERRUPT itself gets no reply. */
        lflush(fs);
        return;
    }
    if (h.opcode == FUSE_FORGET)
        return op_forget(fs, &r);
    if (h.opcode == FUSE_BATCH_FORGET)
        return op_batch_forget(fs, &r);
    if (h.opcode == FUSE_DESTROY) {
        fs->destroyed = 1;
        return reply_ok(fs, &r);
    }

    struct node *n = nodes_get(&fs->nodes, h.nodeid);
    if (!n)
        return reply_err(fs, &r, ESTALE);
    lpath(fs, "path", n);

    switch (h.opcode) {
    case FUSE_LOOKUP: return op_lookup(fs, &r, n);
    case FUSE_GETATTR: return op_getattr(fs, &r, n);
    case FUSE_SETATTR: return op_setattr(fs, &r, n);
    case FUSE_READLINK: return op_readlink(fs, &r, n);
    case FUSE_SYMLINK: return op_symlink(fs, &r, n);
    case FUSE_MKNOD: return op_mknod(fs, &r, n);
    case FUSE_MKDIR: return op_mkdir(fs, &r, n);
    case FUSE_UNLINK: return op_unlink(fs, &r, n, 0);
    case FUSE_RMDIR: return op_unlink(fs, &r, n, 1);
    case FUSE_RENAME: return op_rename(fs, &r, n, 0);
    case FUSE_RENAME2: return op_rename(fs, &r, n, 1);
    case FUSE_LINK: return op_link(fs, &r, n);
    case FUSE_OPEN: return op_open(fs, &r, n);
    case FUSE_CREATE: return op_create(fs, &r, n);
    case FUSE_READ: return op_read(fs, &r);
    case FUSE_WRITE: return op_write(fs, &r);
    case FUSE_STATFS: return op_statfs(fs, &r, n);
    case FUSE_RELEASE: return op_release(fs, &r, 0);
    case FUSE_RELEASEDIR: return op_release(fs, &r, 1);
    case FUSE_FLUSH: return op_flush(fs, &r);
    case FUSE_FSYNC: return op_fsync(fs, &r, 0);
    case FUSE_FSYNCDIR: return op_fsync(fs, &r, 1);
    case FUSE_OPENDIR: return op_opendir(fs, &r, n);
    case FUSE_READDIR: return op_readdir(fs, &r);
    case FUSE_ACCESS: return op_access(fs, &r, n);
    case FUSE_SETXATTR: return op_setxattr(fs, &r, n);
    case FUSE_GETXATTR: return op_getxattr(fs, &r, n);
    case FUSE_LISTXATTR: return op_listxattr(fs, &r, n);
    case FUSE_REMOVEXATTR: return op_removexattr(fs, &r, n);
    default:
        /* ENOSYS tells the kernel "not implemented"; for most opcodes it
         * remembers and stops asking (locks, fallocate, lseek, ...). */
        return reply_err(fs, &r, ENOSYS);
    }
}

/* ---------------------------------------------------------------- setup */

int bbfs_init(struct bbfs *fs, const char *root) {
    memset(fs, 0, sizeof *fs);
    fs->timeout = 1.0;
    fs->devfd = -1;
    fs->send = bbfs_send_dev;
    fs->root = realpath(root, NULL);
    if (!fs->root)
        return -1;
    int fd = open(fs->root, O_PATH | O_DIRECTORY | O_CLOEXEC);
    struct stat st;
    if (fd < 0 || stat_fd(fd, &st) < 0) {
        int e = errno;
        if (fd >= 0)
            close(fd);
        free(fs->root);
        errno = e;
        return -1;
    }
    if (nodes_init(&fs->nodes, fd, st.st_dev, st.st_ino) < 0) {
        close(fd);
        free(fs->root);
        errno = ENOMEM;
        return -1;
    }
    nodes_get(&fs->nodes, FUSE_ROOT_ID)->type = S_IFDIR;
    return 0;
}

void bbfs_destroy(struct bbfs *fs) {
    for (size_t i = 0; i < fs->nhandles; i++)
        if (fs->handles[i].used)
            handle_free(&fs->handles[i]);
    free(fs->handles);
    nodes_destroy(&fs->nodes);
    free(fs->root);
    fs->handles = NULL;
    fs->root = NULL;
}
