/* bbfs: a "Big Brother" pass-through filesystem.
 *
 *   bbfs [options] ROOTDIR MOUNTPOINT
 *
 * Everything under MOUNTPOINT is ROOTDIR's contents, and every call the
 * kernel makes is written to a log file.
 */
#define _GNU_SOURCE
#include "log.h"
#include "ops.h"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

struct bb_opts {
    char *log;
    int help;
    char *root;
    char *mountpoint;
};

enum { KEY_HELP };

static const struct fuse_opt bb_opt_spec[] = {
    { "log=%s", offsetof(struct bb_opts, log), 0 },
    FUSE_OPT_KEY("-h", KEY_HELP),
    FUSE_OPT_KEY("--help", KEY_HELP),
    FUSE_OPT_END
};

static int opt_proc(void *data, const char *arg, int key, struct fuse_args *outargs)
{
    struct bb_opts *o = data;
    (void)outargs;
    if (key == KEY_HELP) {
        o->help = 1;
        return 1;               /* keep it, so libfuse prints its options too */
    }
    if (key == FUSE_OPT_KEY_NONOPT) {
        if (!o->root) {
            o->root = strdup(arg);
            return 0;           /* consume: libfuse must not see ROOTDIR */
        }
        if (!o->mountpoint) {
            o->mountpoint = strdup(arg);
            return 1;           /* keep: libfuse mounts here */
        }
        fprintf(stderr, "bbfs: unexpected argument '%s'\n", arg);
        return -1;
    }
    return 1;
}

static void usage(const char *prog)
{
    printf("usage: %s [options] ROOTDIR MOUNTPOINT\n\n"
           "Mirrors ROOTDIR at MOUNTPOINT and logs every filesystem call.\n\n"
           "bbfs options:\n"
           "    -o log=FILE            log file (default: ./bbfs.log)\n\n",
           prog);
}

/* Is child equal to parent or below it? Both must be canonical paths. */
static int is_within(const char *child, const char *parent)
{
    size_t n = strlen(parent);
    if (strcmp(parent, "/") == 0)
        return 1;
    return strncmp(child, parent, n) == 0 && (child[n] == '\0' || child[n] == '/');
}

int main(int argc, char *argv[])
{
    struct fuse_args args = FUSE_ARGS_INIT(argc, argv);
    struct bb_opts o = { 0 };

    if (fuse_opt_parse(&args, &o, bb_opt_spec, opt_proc) == -1)
        return 1;

    if (o.help) {
        usage(argv[0]);
        return fuse_main(args.argc, args.argv, &bb_ops, NULL);
    }
    if (!o.root || !o.mountpoint) {
        usage(argv[0]);
        return 1;
    }

    /* fuse_main() daemonizes and chdir("/")s unless -f is given, so relative
     * paths would break afterwards. Resolve and open everything now. */
    char root[PATH_MAX], mnt[PATH_MAX];
    if (!realpath(o.root, root)) {
        fprintf(stderr, "bbfs: %s: %s\n", o.root, strerror(errno));
        return 1;
    }
    if (!realpath(o.mountpoint, mnt)) {
        fprintf(stderr, "bbfs: %s: %s\n", o.mountpoint, strerror(errno));
        return 1;
    }

    /* MOUNTPOINT == ROOTDIR is fine: rootfd is opened before the mount covers
     * the directory, so we keep reaching the real files underneath (an
     * overlay that logs access to a directory in place). A mountpoint strictly
     * inside ROOTDIR is not: the mount contains itself (find reports a
     * "File system loop"), and looking up that entry makes the daemon stat
     * its own mountpoint, i.e. call into itself. With -s there is only one
     * thread, so it waits on itself until the connection is aborted. */
    if (strcmp(root, mnt) != 0 && is_within(mnt, root)) {
        fprintf(stderr, "bbfs: mountpoint %s is inside the root %s\n", mnt, root);
        return 1;
    }

    bb_state.rootfd = open(root, O_PATH | O_DIRECTORY | O_CLOEXEC);
    if (bb_state.rootfd < 0) {
        fprintf(stderr, "bbfs: %s: %s\n", root, strerror(errno));
        return 1;
    }
    bb_state.euid = geteuid();

    const char *logpath = o.log ? o.log : "bbfs.log";
    int r = log_open(logpath);
    if (r < 0) {
        fprintf(stderr, "bbfs: log %s: %s\n", logpath, strerror(-r));
        return 1;
    }
    char logreal[PATH_MAX];
    if (realpath(logpath, logreal) && is_within(logreal, root))
        fprintf(stderr, "bbfs: warning: the log %s is inside the root, so reading it "
                        "through the mount logs the reads into it\n", logreal);

    /* The kernel applies the caller's umask before calling us. Our own umask
     * must not mask the mode a second time. */
    umask(0);

    /* Let the kernel check permissions against the calling user's uid/gid.
     * Without this, a root daemon with -o allow_other would let anyone read
     * or write anything in the root. */
    fuse_opt_add_arg(&args, "-odefault_permissions");

    /* libfuse 3.14.0's fuse_main() leaves max_idle_threads at UINT_MAX and
     * then complains "Ignoring invalid max threads value 4294967295". Set the
     * old default of 10, before the user's options so theirs still wins. */
    fuse_opt_insert_arg(&args, 1, "-omax_idle_threads=10");

    log_note("bbfs starting: root=%s mountpoint=%s", q(root), q(mnt));
    r = fuse_main(args.argc, args.argv, &bb_ops, NULL);
    log_close();
    fuse_opt_free_args(&args);
    free(o.root);
    free(o.mountpoint);
    free(o.log);
    return r;
}
