# Learning: a FUSE filesystem in C (bbfs, the "Big Brother" filesystem)

**Source:** "Writing a FUSE Filesystem: a Tutorial" by Joseph J. Pfeiffer, Jr. (New Mexico State
University), listed as "Write a FUSE Filesystem" in the C/C++ section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The build environment couldn't reach www.cs.nmsu.edu (the proxy refused it). So this project keeps
the tutorial's idea, **BBFS**: a pass-through filesystem that mirrors one directory at a mountpoint
and logs every call the kernel makes. It does not follow the tutorial's text or code. The tutorial
targets the FUSE 2 API. This version is written from scratch on **libfuse 3** (3.14).

> Written by the daily-project routine (Claude), not by the repo owner.

## What it is

```
bbfs [-o log=FILE] [fuse options] ROOTDIR MOUNTPOINT
```

- Everything under `MOUNTPOINT` is the contents of `ROOTDIR`. You can read, write, rename, link,
  symlink, chmod/chown, truncate, use xattrs, sparse files (`SEEK_DATA`/`SEEK_HOLE`), `fallocate`
  and `copy_file_range`. All 35 operations are passed through to the real directory.
- Every call goes into the log as one line, with the calling process and its result:

```
2026-12-07T05:08:11.621290Z [pid 886 uid 0] open("/a.txt", flags=0102001) = 6
2026-12-07T05:08:11.621455Z [pid 886 uid 0] write("@/a.txt", size=5, off=6, fh=6) = 5
2026-12-07T05:08:11.621509Z [pid 0 uid 0] release("@/a.txt", fh=6) = 0
2026-12-07T05:08:11.622569Z [pid 909 uid 0] mkdir("/d", 0755) = 0
2026-12-07T05:08:11.625640Z [pid 911 uid 0] readlink("/d/l") -> "../a.txt" = 0
2026-12-07T05:08:11.627681Z [pid 912 uid 0] rename("/a.txt", "/b.txt", flags=1) = 0
2026-12-07T05:07:19.935858Z [pid 847 uid 0] getxattr("/a.txt", "security.selinux", size=255) = -ENODATA
```

  That is `echo more >> a.txt`, `mkdir d`, `ln -s ../a.txt d/l`, `cat d/l` and `mv a.txt b.txt`.
  A path written as `"@/a.txt"` is the name the file was opened under (more on that below).
- `bbfs DIR DIR` (the same directory twice) also works. It mounts over the directory and logs every
  access to it in place.

## Run it

You need Linux, a C compiler, libfuse 3 and `/dev/fuse`.

```
sudo apt install libfuse3-dev fuse3      # Debian/Ubuntu
make                                     # builds ./bbfs
mkdir -p /tmp/root /tmp/mnt
./bbfs -o log=/tmp/bbfs.log /tmp/root /tmp/mnt
ls -la /tmp/mnt; echo hi > /tmp/mnt/x; tail /tmp/bbfs.log
fusermount3 -u /tmp/mnt

make test        # 61 unit checks + 1267 checks against a real mount (~15 s)
make test-asan   # the same, built with AddressSanitizer + UndefinedBehaviorSanitizer
```

Add `-f` to keep it in the foreground and `-s` to run it single-threaded. Run as root,
`-o allow_other` lets other users into the mount. `make test` runs as root, so it can test other
users too (it switches to uid 1000 in a child process). Run as another user, those tests are
skipped.

**Windows 11:** FUSE is a Linux kernel interface, so use WSL2 (`wsl --install -d Ubuntu`), then
use the apt line above inside it. I only tested on Linux (kernel 6.18, libfuse 3.14, ext4).

## Layout

| Path | What it does |
| --- | --- |
| `src/main.c` | Option parsing (`-o log=`, ROOTDIR/MOUNTPOINT), path checks, opening the root and the log before the mount, `umask(0)`, forcing `default_permissions` |
| `src/ops.c` | The 35 `fuse_operations`. Confined path lookup (`bb_loc_get`), handing new files to the calling user, per-open file handles, readdir with resumable offsets |
| `src/log.c` | One `write(2)` per line, quoting and escaping of names, errno names (`-ENOENT`) |
| `tests/unit_tests.c` | Calls the operations directly, with no mount. Covers escaping and log lines, plus symlink and `..` escape attempts that a real mount would never send |
| `tests/fs_tests.c` | Mounts bbfs and checks it through normal syscalls: 17 feature tests, a 4000-operation differential test against a plain directory, log integrity, overlay mode, and the refusal to mount inside the root |

## What I learned

- **A FUSE filesystem is a server.** The kernel turns each syscall on the mount into a request on
  `/dev/fuse`. libfuse reads the request, calls my function with a path, and sends my return value
  back. That return value is `0` or `-errno` (or a byte count), and the kernel gives it to the
  calling program unchanged. The log shows how chatty this is. One `cat file` is ten
  requests: an `open`, a `read`, a `flush`, a `release` and six `getattr`s. Plain `ls -la` also asks for
  `security.selinux` and other xattrs. The test run logged 63,000 calls.
- **I made a C macro bug that ran every syscall twice.** My first version had
  `#define NEG(r) ((r) < 0 ? -errno : (r))`. `NEG(close(d))` expands to two `close` calls: the
  first succeeds, and the second fails. Every `flush` and `release` returned `-EPERM`, and every
  `mkdir` ran twice. The first smoke test showed `flush(...) = -EPERM` in the log, which gave it
  away. It is now a `static inline` function.
- **Building paths as strings can escape the root.** The tutorial builds `rootdir + path` and
  calls `lstat()` etc. on the result. The kernel resolves symlinks inside the mount itself, so normal
  paths reach the daemon free of symlinks. But between the kernel's lookup and my syscall, someone
  with access to the backing directory can replace `a/` with a symlink to `/`. A string path then
  follows it. Here the parent directory is opened with
  `openat2(rootfd, dir, RESOLVE_BENEATH | RESOLVE_NO_SYMLINKS)`, and the last component is used with
  `*at()` calls and `AT_SYMLINK_NOFOLLOW` / `O_NOFOLLOW`. The unit tests feed in exactly those paths
  (`/escape/secret`, `/sub/../../outside`, truncating through a final symlink) and get `ELOOP` /
  `EXDEV` back, and the file outside the root is untouched.
  The xattr calls have no `*at()` versions in glibc 2.39. They open the target with `O_PATH` and use
  `/proc/self/fd/N` as the path.
- **The daemon's umask applies a second time.** The kernel already applies the caller's umask to
  the mode before it reaches `create`/`mkdir`. If the daemon keeps its own umask of `022`,
  `open(..., 0666)` from a program with `umask 0` creates a `0644` file. `main` calls `umask(0)`,
  and a test checks 0666/0600/0755 under three different umasks.
- **The kernel checks permissions only if asked.** Without `-o default_permissions`, the kernel
  lets every request through, and the daemon's own credentials decide. With a root daemon and
  `allow_other`, any user could read any file. bbfs always adds `default_permissions`. A test runs
  as uid 1000 and gets `EACCES` on a root-only `0600` file and `EPERM` on chmod.
- **New files belong to whoever created them, not to the daemon.** A root daemon's `mkdir` creates
  a root-owned directory. After creating anything, bbfs `fchown`s it to the caller's uid/gid from
  `fuse_get_context()`. It keeps the parent's group when the parent is setgid, like the kernel does.
  The tests check this for files, directories, symlinks and a setgid directory.
- **Files that are deleted while open made me change my design.** At first I set
  `hard_remove = 1`, so unlink removes the file at once and the open file keeps working through the
  descriptor bbfs holds. `read` and `write` did keep working, but **`fstat()` failed with
  `ESTALE`**. The kernel's GETATTR for `fstat` carries no file handle, and libfuse has no path left
  for that inode. I went back to the libfuse default: on unlink, the library renames the open file
  to `.fuse_hiddenXXXX` and deletes it on release. That has its own known flaw, which the test also
  covers: until the file is closed, `rmdir` on its directory fails with `ENOTEMPTY`. Only the
  low-level (inode-based) API avoids both problems.
- **libfuse stops giving you paths for open files.** With `nullpath_ok`, `read`, `write`, `flush`,
  `release` etc. get `path == NULL`, and you work from the handle. libfuse no longer has to rebuild
  the path, and the calls keep working after a rename. But a log full of `read(NULL)` is useless,
  so each open file's handle stores the path it was opened under, and the log prints it as
  `"@/name"`. The `@` means the name at open time, which may be stale after a rename.
- **`flush` is not `close`.** `flush` runs on every `close(2)` of any descriptor that refers to the
  open file, including dups and inherited copies after `fork`. `release` runs once, when the last
  one is gone. bbfs's `flush` closes a `dup()` of its own fd. That releases POSIX locks the caller
  took through bbfs, without closing the real descriptor. The log shows `flush` coming from the
  calling pid, while `release` comes from `pid 0`: it is asynchronous, and the test has to wait
  briefly before it can see the hidden file disappear.
- **Large directories need resumable offsets.** The kernel reads a directory in chunks. Each entry
  carries a `d_off` cookie, and the next `readdir` call starts from it. bbfs passes `telldir()`
  values as the cookies. If the reply buffer fills, it keeps the entry that didn't fit for the next
  call. A test creates 3000 files, lists them, then `rewinddir`s and lists them again. It finds no
  duplicates and nothing missing.
- **One `write(2)` per log line keeps concurrent threads from interleaving.** libfuse runs requests
  on a pool of threads. Each line is formatted into a thread-local buffer and written with one
  `write` to an `O_APPEND` descriptor. Linux holds the inode lock for the whole append, so lines
  never interleave. (POSIX doesn't promise this for regular files.) The test runs 8 writer threads
  and then checks that every one of the 63,000 lines is a complete record.
- **Without escaping, file names can fake log entries.** A file named `"evil\nfake = 0"` would
  write a forged line into a naive log, and a name containing `ESC[2J` would clear the terminal of
  anyone who `cat`s the log. Every name is quoted, and anything outside printable ASCII is escaped
  (`\n`, `\"`, `\x1b`). Both names are tested. One cost: UTF-8 names appear as `\xc3\xa9`.
- **Opening descriptors before the mount solves two problems.** `fuse_main` daemonizes and
  `chdir("/")`s, so relative ROOTDIR and log paths would break afterwards. bbfs opens the root as
  an `O_PATH` descriptor, and the log as a file, before mounting, and never uses the paths again.
  This also makes `bbfs DIR DIR` work: the descriptor still reaches the original directory
  underneath the mount. A mountpoint *strictly inside* the root is refused. I removed the check
  once to see what happens. `find` reported a "File system loop" (inode numbers pass through, so it
  noticed). With `-s`, a `stat` of the inner mountpoint hung for 71 s, until I aborted the
  connection through `/sys/fs/fuse/connections/N/abort`. The single thread was waiting on a request
  to itself. Even `timeout` couldn't kill the `stat`: it was stuck in the kernel.
- **A differential test catches mismatches I wouldn't think to test.** The same 4000 seeded random
  operations (write at an offset, truncate, unlink, mkdir/rmdir, rename with and without
  `NOREPLACE`/`EXCHANGE`, link, symlink, read, lstat) run in the mount and in a plain directory. The
  test requires the same return value and the same errno each time, and an identical tree at the
  end. It passed on the first run. That says more about the confined-lookup design than the
  hand-written tests do.
- **Some details from watching the log:** `mv` now calls `renameat2(RENAME_NOREPLACE)` (`flags=1`
  above), so the `rename` op must pass flags through. `echo >> file` opens with `O_APPEND`, and the
  kernel sends the write with the offset already set to the end. The kernel sends writes in 1 MiB
  requests. On this VM, a 512 MiB `dd` wrote at about 700 MB/s through the mount and 1.1 GB/s
  directly, and read at 1.8 GB/s through the mount and 4.0 GB/s directly (one run each, page cache
  not controlled). It produced a 5652-line log.
- **libfuse 3.14.0 has a wart.** `fuse_main` prints "Ignoring invalid max threads value 4294967295"
  on every start, because it leaves `max_idle_threads` at `UINT_MAX`. bbfs inserts
  `-o max_idle_threads=10` before the user's options, so an explicit setting still wins. Also,
  `fuse_get_context()` must not be called before a FUSE session exists. Its pthread key hasn't been
  created yet, and AddressSanitizer caught it returning ASan's own data in the unit tests. bbfs now
  only calls it after `init`.

## Not implemented

- `ioctl`, `poll`, `flock`/POSIX `lock` handlers. Locks taken through the mount are handled by the
  kernel locally, and are not forwarded to the backing file.
- `read_buf`/`write_buf` (splice, so data isn't copied through the daemon), and passthrough mode
  (`FUSE_PASSTHROUGH`, kernel 6.9+), which hands reads and writes to the backing file in the kernel.
- Log rotation, or filtering which calls are logged.
- Attribute caching. `attr_timeout`/`entry_timeout` are 0, so changes made directly in ROOTDIR show
  up at once (a test checks this), at the cost of a `getattr` round trip for almost every syscall.

## Things I'd do next

- Rewrite it on the low-level API (`fuse_lowlevel_ops`, inode numbers instead of paths). That
  removes the `.fuse_hidden` workaround, and libfuse no longer has to build a path string for every
  request.
- Add `-o cache=N` and measure how much of the log (and the throughput gap) is `getattr` traffic.
- A `bbfs-stats` tool that summarizes a log: calls per op, the slowest calls (by adding durations
  to each line), and errors by path.
- Use kernel FUSE passthrough for `read`/`write` and compare with the `dd` numbers above.
