/* main.c - mount /dev/fuse over the mountpoint and serve requests.
 *
 * usage: bbfs [-f] [-d] [-t seconds] [-l logfile] rootdir mountpoint
 */
#include "bbfs.h"

#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/stat.h>
#include <unistd.h>

static volatile sig_atomic_t stop_signal;

static void on_signal(int sig)
{
    stop_signal = sig;
}

static void usage(void)
{
    fprintf(stderr,
            "usage: bbfs [-f] [-d] [-t seconds] [-l logfile] rootdir mountpoint\n"
            "  -f          stay in the foreground\n"
            "  -d          also print every request to stderr (implies -f)\n"
            "  -t seconds  how long the kernel may cache names and attributes (default 1)\n"
            "  -l logfile  where to write the log (default ./bbfs.log)\n");
    exit(2);
}

/* Is `path` inside directory `dir`? Both must already be canonical. */
static int path_within(const char *path, const char *dir)
{
    size_t n = strlen(dir);
    if (n == 1)
        return 1;
    return strncmp(path, dir, n) == 0 && (path[n] == '/' || path[n] == '\0');
}

/* realpath() for a file that may not exist yet: canonicalise its directory. */
static int canonical_file(const char *file, char out[PATH_MAX])
{
    char dir[PATH_MAX];
    snprintf(dir, sizeof dir, "%s", file);
    char *slash = strrchr(dir, '/');
    const char *base = file;
    if (slash) {
        base = file + (slash - dir) + 1;
        if (slash == dir)
            slash[1] = '\0';
        else
            *slash = '\0';
    } else {
        snprintf(dir, sizeof dir, ".");
    }
    char rdir[PATH_MAX];
    if (!realpath(dir, rdir))
        return -1;
    int w = snprintf(out, PATH_MAX, "%s/%s", strcmp(rdir, "/") ? rdir : "", base);
    if (w < 0 || w >= PATH_MAX) {
        errno = ENAMETOOLONG;
        return -1;
    }
    return 0;
}

static int serve(struct fs *fs)
{
    /* Block the stop signals except while waiting in ppoll(), so a signal
     * that lands between "check the flag" and "wait" cannot be lost. */
    sigset_t block, waitmask;
    sigemptyset(&block);
    sigaddset(&block, SIGINT);
    sigaddset(&block, SIGTERM);
    sigaddset(&block, SIGHUP);
    sigprocmask(SIG_BLOCK, &block, &waitmask);
    sigdelset(&waitmask, SIGINT);
    sigdelset(&waitmask, SIGTERM);
    sigdelset(&waitmask, SIGHUP);

    while (!stop_signal && !fs->destroyed) {
        struct pollfd pfd = { .fd = fs->devfd, .events = POLLIN };
        int pr = ppoll(&pfd, 1, NULL, &waitmask);
        if (pr < 0) {
            if (errno == EINTR)
                continue;
            log_msg("poll: %s", strerror(errno));
            return -1;
        }
        ssize_t n = read(fs->devfd, fs->in, BBFS_BUFSIZE);
        if (n < 0) {
            if (errno == EINTR || errno == EAGAIN || errno == ENOENT)
                continue; /* ENOENT: the request was interrupted before we read it */
            if (errno == ENODEV) {
                log_msg("filesystem was unmounted");
                return 0;
            }
            log_msg("read /dev/fuse: %s", strerror(errno));
            return -1;
        }
        fs_dispatch(fs, (size_t)n);
    }
    if (stop_signal)
        log_msg("caught signal %d, unmounting", (int)stop_signal);
    return 0;
}

int main(int argc, char **argv)
{
    int foreground = 0, debug = 0, opt;
    double timeout = 1.0;
    const char *logfile = "bbfs.log";
    while ((opt = getopt(argc, argv, "fdt:l:h")) != -1) {
        switch (opt) {
        case 'f': foreground = 1; break;
        case 'd': debug = foreground = 1; break;
        case 't': {
            char *e;
            timeout = strtod(optarg, &e);
            if (*e || timeout < 0 || timeout > 1e6)
                usage();
            break;
        }
        case 'l': logfile = optarg; break;
        default: usage();
        }
    }
    if (argc - optind != 2)
        usage();

    char root[PATH_MAX], mnt[PATH_MAX], logpath[PATH_MAX];
    if (!realpath(argv[optind], root)) {
        fprintf(stderr, "bbfs: rootdir %s: %s\n", argv[optind], strerror(errno));
        return 1;
    }
    if (!realpath(argv[optind + 1], mnt)) {
        fprintf(stderr, "bbfs: mountpoint %s: %s\n", argv[optind + 1], strerror(errno));
        return 1;
    }
    if (canonical_file(logfile, logpath) < 0) {
        fprintf(stderr, "bbfs: logfile %s: %s\n", logfile, strerror(errno));
        return 1;
    }
    /* The daemon is the only thing that answers requests on the mount. If it
     * wrote its log into the mount, its own write would wait for itself. */
    if (path_within(logpath, mnt)) {
        fprintf(stderr, "bbfs: the log file must not be inside the mountpoint\n");
        return 1;
    }

    /* Open the root before mounting, so mounting on top of rootdir itself
     * still leaves us a handle on the directory underneath. */
    int root_fd = open(root, O_PATH | O_DIRECTORY | O_CLOEXEC);
    struct stat rst;
    if (root_fd < 0 || fstat(root_fd, &rst) < 0) {
        fprintf(stderr, "bbfs: %s: %s\n", root, strerror(errno));
        return 1;
    }
    struct stat mst;
    if (stat(mnt, &mst) < 0 || !S_ISDIR(mst.st_mode)) {
        fprintf(stderr, "bbfs: mountpoint %s is not a directory\n", mnt);
        return 1;
    }
    if (log_open(logpath, root, debug) < 0) {
        fprintf(stderr, "bbfs: cannot open log %s: %s\n", logpath, strerror(errno));
        return 1;
    }

    /* The kernel already applied the caller's umask to the modes it sends
     * us; ours must not strip bits a second time. */
    umask(0);

    struct fs fs;
    memset(&fs, 0, sizeof fs);
    fs.timeout = timeout;
    fs.in = malloc(BBFS_BUFSIZE);
    fs.out = malloc(BBFS_BUFSIZE);
    if (!fs.in || !fs.out || nodes_init(&fs.nodes, root_fd, rst.st_dev, rst.st_ino) < 0) {
        fprintf(stderr, "bbfs: out of memory\n");
        return 1;
    }

    fs.devfd = open("/dev/fuse", O_RDWR | O_CLOEXEC);
    if (fs.devfd < 0) {
        fprintf(stderr, "bbfs: /dev/fuse: %s\n", strerror(errno));
        return 1;
    }
    /* This is what fusermount does for libfuse: hand the kernel our end of
     * /dev/fuse plus the root's file type and owner. default_permissions makes
     * the kernel check mode bits itself, as a normal filesystem would. */
    char opts[256];
    snprintf(opts, sizeof opts, "fd=%d,rootmode=%o,user_id=%u,group_id=%u,default_permissions",
             fs.devfd, rst.st_mode & S_IFMT, getuid(), getgid());
    if (mount("bbfs", mnt, "fuse.bbfs", MS_NOSUID | MS_NODEV, opts) < 0) {
        fprintf(stderr, "bbfs: mount %s: %s%s\n", mnt, strerror(errno),
                errno == EPERM ? " (mounting needs root / CAP_SYS_ADMIN)" : "");
        return 1;
    }
    log_msg("mounted %s on %s (timeout %.3fs)", root, mnt, timeout);

    struct sigaction sa;
    memset(&sa, 0, sizeof sa);
    sa.sa_handler = on_signal; /* no SA_RESTART: we want ppoll to return */
    sigaction(SIGINT, &sa, NULL);
    sigaction(SIGTERM, &sa, NULL);
    sigaction(SIGHUP, &sa, NULL);
    signal(SIGPIPE, SIG_IGN);

    if (!foreground) {
        pid_t pid = fork();
        if (pid < 0) {
            perror("bbfs: fork");
            umount2(mnt, MNT_DETACH);
            return 1;
        }
        if (pid > 0)
            return 0; /* the mount is already live; the child serves it */
        setsid();
        if (chdir("/") < 0)
            return 1;
        int nul = open("/dev/null", O_RDWR);
        if (nul >= 0) {
            dup2(nul, 0);
            dup2(nul, 1);
            dup2(nul, 2);
            if (nul > 2)
                close(nul);
        }
    }

    int rc = serve(&fs);
    if (umount2(mnt, MNT_DETACH) < 0 && errno != EINVAL && errno != ENOENT)
        log_msg("umount %s: %s", mnt, strerror(errno));
    close(fs.devfd);
    log_msg("exiting; %zu nodes were still referenced", fs.nodes.count);
    nodes_destroy(&fs.nodes); /* closes root_fd too */
    free(fs.in);
    free(fs.out);
    log_close();
    return rc < 0 ? 1 : 0;
}
