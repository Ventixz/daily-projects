/* main.c - parse arguments, mount, and run the request loop.
 *
 * There is no libfuse here. Mounting is one mount(2) call that hands the
 * kernel an open /dev/fuse descriptor; after that the kernel writes requests
 * to that descriptor and we write replies back.
 */
#define _GNU_SOURCE
#include "bbfs.h"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mount.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>

static volatile sig_atomic_t stop_requested;

static void on_signal(int sig) {
    (void)sig;
    stop_requested = 1;
}

static void usage(FILE *f) {
    fprintf(f,
            "usage: bbfs [options] ROOTDIR MOUNTPOINT\n"
            "\n"
            "Mirror ROOTDIR at MOUNTPOINT and log every filesystem request.\n"
            "\n"
            "  -f           stay in the foreground (default: detach once mounted)\n"
            "  -l FILE      log file (default: bbfs.log in the current directory)\n"
            "  -q           no log\n"
            "  -t SECONDS   how long the kernel may cache names and attributes (default 1)\n"
            "  -o allow_other   let other users use the mount\n"
            "\n"
            "Unmount with: umount MOUNTPOINT (or Ctrl-C with -f)\n");
}

/* Is `inner` strictly below `outer`? Both are realpath()s. */
static int strictly_inside(const char *inner, const char *outer) {
    size_t n = strlen(outer);
    if (strcmp(outer, "/") == 0)
        return strcmp(inner, "/") != 0;
    return strncmp(inner, outer, n) == 0 && inner[n] == '/';
}

static void raise_fd_limit(void) {
    /* Every inode the kernel knows about costs us one O_PATH descriptor. */
    struct rlimit rl;
    if (getrlimit(RLIMIT_NOFILE, &rl) == 0 && rl.rlim_cur < rl.rlim_max) {
        rl.rlim_cur = rl.rlim_max;
        setrlimit(RLIMIT_NOFILE, &rl);
    }
}

int main(int argc, char **argv) {
    int foreground = 0, quiet = 0, allow_other = 0;
    const char *logpath = "bbfs.log";
    double timeout = 1.0;
    int c;
    while ((c = getopt(argc, argv, "fl:qt:o:h")) != -1) {
        switch (c) {
        case 'f': foreground = 1; break;
        case 'l': logpath = optarg; break;
        case 'q': quiet = 1; break;
        case 't': {
            char *end;
            timeout = strtod(optarg, &end);
            if (*end || timeout < 0 || timeout > 86400) {
                fprintf(stderr, "bbfs: bad timeout '%s'\n", optarg);
                return 2;
            }
            break;
        }
        case 'o':
            if (strcmp(optarg, "allow_other") != 0) {
                fprintf(stderr, "bbfs: unknown option -o %s\n", optarg);
                return 2;
            }
            allow_other = 1;
            break;
        case 'h': usage(stdout); return 0;
        default: usage(stderr); return 2;
        }
    }
    if (argc - optind != 2) {
        usage(stderr);
        return 2;
    }

    struct bbfs fs;
    if (bbfs_init(&fs, argv[optind]) < 0) {
        fprintf(stderr, "bbfs: %s: %s\n", argv[optind], strerror(errno));
        return 1;
    }
    fs.timeout = timeout;
    fs.chown_new = geteuid() == 0;

    char *mnt = realpath(argv[optind + 1], NULL);
    struct stat mst;
    if (!mnt || stat(mnt, &mst) < 0 || !S_ISDIR(mst.st_mode)) {
        fprintf(stderr, "bbfs: %s: not a directory\n", argv[optind + 1]);
        return 1;
    }
    /* A mount point inside the root would loop back into this process: to
     * answer a request we'd look up a name under the root, cross the mount,
     * and wait for a reply from ourselves. Single-threaded, that's a hang.
     * Mounting right on top of the root is fine; we keep a handle on the
     * directory underneath, and never walk through the mount point. */
    if (strictly_inside(mnt, fs.root)) {
        fprintf(stderr, "bbfs: mount point %s is inside the root %s; that would deadlock\n", mnt, fs.root);
        return 1;
    }

    if (!quiet) {
        fs.log = fopen(logpath, "a");
        if (!fs.log) {
            fprintf(stderr, "bbfs: %s: %s\n", logpath, strerror(errno));
            return 1;
        }
    }

    raise_fd_limit();
    /* The kernel has already applied the caller's umask to every mode it
     * sends. Ours must not take a second bite. */
    umask(0);

    int devfd = open("/dev/fuse", O_RDWR | O_CLOEXEC);
    if (devfd < 0) {
        fprintf(stderr, "bbfs: /dev/fuse: %s\n", strerror(errno));
        return 1;
    }
    fs.devfd = devfd;

    struct stat rst;
    stat(fs.root, &rst);
    char opts[256];
    /* default_permissions: let the kernel check mode bits against the
     * attributes we report. Without it, a root daemon would let anyone who
     * can reach the mount read anything. */
    snprintf(opts, sizeof opts, "fd=%d,rootmode=%o,user_id=%u,group_id=%u,default_permissions%s",
             devfd, rst.st_mode & S_IFMT, getuid(), getgid(), allow_other ? ",allow_other" : "");
    if (mount("bbfs", mnt, "fuse.bbfs", MS_NOSUID | MS_NODEV, opts) < 0) {
        fprintf(stderr, "bbfs: mount %s: %s%s\n", mnt, strerror(errno),
                errno == EPERM ? " (mount(2) needs root; libfuse uses the setuid fusermount3 helper instead)" : "");
        return 1;
    }

    if (fs.log)
        fprintf(fs.log, "# bbfs: mounted %s at %s\n", fs.root, mnt), fflush(fs.log);

    if (!foreground) {
        /* Detach only after the mount exists, so `bbfs a b && ls b` works. */
        pid_t pid = fork();
        if (pid < 0) {
            perror("bbfs: fork");
            umount2(mnt, MNT_DETACH);
            return 1;
        }
        if (pid > 0)
            _exit(0);
        setsid();
        int null = open("/dev/null", O_RDWR);
        if (null >= 0) {
            dup2(null, 0);
            dup2(null, 1);
            dup2(null, 2);
            if (null > 2)
                close(null);
        }
    }
    if (chdir("/") < 0) { /* don't keep any directory busy */
    }

    struct sigaction sa = {.sa_handler = on_signal}; /* no SA_RESTART: read() must return EINTR */
    sigemptyset(&sa.sa_mask);
    sigaction(SIGINT, &sa, NULL);
    sigaction(SIGTERM, &sa, NULL);
    sigaction(SIGHUP, &sa, NULL);
    signal(SIGPIPE, SIG_IGN);

    char *buf = malloc(BBFS_BUFSIZE);
    if (!buf)
        return 1;
    int status = 0;
    for (;;) {
        if (stop_requested) {
            /* Lazy unmount: it disappears now; busy files finish first. The
             * kernel then ends the connection and read() returns ENODEV. */
            umount2(mnt, MNT_DETACH);
            stop_requested = 0;
        }
        ssize_t n = read(devfd, buf, BBFS_BUFSIZE);
        if (n < 0) {
            if (errno == EINTR || errno == EAGAIN)
                continue;
            if (errno == ENOENT) /* the request went away before we read it; libfuse retries too */
                continue;
            if (errno == ENODEV) /* unmounted */
                break;
            fprintf(stderr, "bbfs: read /dev/fuse: %s\n", strerror(errno));
            status = 1;
            break;
        }
        bbfs_handle(&fs, buf, (size_t)n);
        if (fs.destroyed)
            break;
    }
    if (fs.log)
        fprintf(fs.log, "# bbfs: unmounted, %zu nodes still known\n", fs.nodes.count), fclose(fs.log);
    fs.log = NULL;
    free(buf);
    close(devfd);
    bbfs_destroy(&fs);
    free(mnt);
    return status;
}
