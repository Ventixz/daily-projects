# Learning: Write a FUSE Filesystem (Big Brother File System in C, no libfuse)

**Source:** Joseph J. Pfeiffer, "Writing a FUSE Filesystem: a Tutorial", from the C/C++ section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial builds **BBFS, the "Big Brother File System"**. BBFS mirrors an existing directory at a
mountpoint and logs every call the kernel makes, so you can watch what `ls`, `cp` or `mv` actually ask a
filesystem to do.

I couldn't read the tutorial: the build environment's proxy refused www.cs.nmsu.edu (HTTP 403). So this
project follows the tutorial's subject, not its text. One deliberate change: the tutorial uses libfuse's
high-level, path-based API. This version has **no libfuse at all**. It opens `/dev/fuse`, calls `mount(2)`
itself, and speaks the kernel's FUSE wire protocol directly with the structs in `<linux/fuse.h>`. That
puts in view the layer libfuse normally hides.

> Written by the daily-project routine (Claude), not by the repo owner.

## Run it

Linux only, and mounting needs root (`mount(2)` needs CAP_SYS_ADMIN; libfuse gets around that with the
setuid `fusermount` helper, which this project does not use).

```
make
mkdir -p /tmp/demo/root /tmp/demo/mnt && cd /tmp/demo
echo hello > root/hello.txt
/path/to/bbfs root mnt            # forks into the background once mounted
echo notes > mnt/notes.txt
mv mnt/notes.txt mnt/renamed.txt
cat root/renamed.txt              # -> notes   (it really is a passthrough)
umount mnt                        # the daemon sees ENODEV and exits
```

Options: `-f` stays in the foreground, `-d` also prints the log to stderr, `-t SECONDS` sets how long the
kernel may cache names and attributes (default 1), and `-l FILE` sets the log path (default `./bbfs.log`).
SIGINT, SIGTERM and SIGHUP unmount cleanly.

Here is an excerpt of `bbfs.log` from exactly that session (timestamps trimmed):

```
[2] INIT node 0
    kernel speaks 7.45, we speak 7.39
[8] CREATE / (uid 0 pid 1134)
    name="notes.txt" mode=0644 flags=0101101 -> fh 6
    -> node 2 (nlookup 1)
[10] FLUSH /notes.txt (uid 0 pid 1134)
[14] WRITE /notes.txt (uid 0 pid 1134)
    fh=6 size=6 offset=0
[16] FLUSH /notes.txt (uid 0 pid 1134)
[18] RELEASE /notes.txt (uid 0 pid 0)
[24] RENAME2 / (uid 0 pid 1143)
    "notes.txt" -> "renamed.txt" in /, flags=1
filesystem was unmounted
exiting; 2 nodes were still referenced
```

This short log already shows three things. There are **two FLUSHes** for one `echo`, because the shell
`dup2`s the file onto stdout and FLUSH runs on every `close()` of every descriptor, while RELEASE runs once
when the last one goes. `mv` sends **RENAME2 with flags=1**, which is `RENAME_NOREPLACE`. And INIT is a
**version negotiation**: the kernel offered protocol 7.45, we only know 7.39, and both sides settle on the
lower one.

## Tests

`make test` runs two programs.

- `tests/test_nodes`: 22 unit checks on the node table, built with ASan and UBSan. No root needed.
- `tests/test_mount`: mounts bbfs for real and runs **145 checks** through ordinary syscalls, comparing each
  result with the backing directory. It exits 77 ("skipped") without root or `/dev/fuse`. It covers:
  - creating, reading and writing files, plus 3 MiB of random-offset I/O. Writes are bigger than the
    128 KiB `max_write`, so the kernel splits them into several WRITE requests.
  - `O_APPEND`, truncate up and down, and `O_TRUNC` on open.
  - error codes: ENOENT, EEXIST, ENOTEMPTY, ENOTDIR, EISDIR.
  - a 600-entry directory read with a `rewinddir` partway through.
  - rename within a directory, across directories, and over an existing file; `RENAME_NOREPLACE` and
    `RENAME_EXCHANGE`.
  - renaming a directory while a file inside it is open; writing to a file after unlinking it.
  - symlinks (including dangling ones), hard links (same `st_ino`, `nlink`), chmod, chown, lchown,
    nanosecond `utimensat` and `UTIME_NOW`.
  - FIFOs, statfs, and user xattrs, including the size-probe and ERANGE protocol.
  - `cp -a /usr/include/linux` into the mount, then `diff -r` against both copies.
  - FORGET after dropping the kernel's caches.
  - the contents of the log.
  - SIGTERM unmounting the filesystem; a second mount with `-t 0` that sees changes made directly to the
    backing dir; an external `umount` making the daemon exit 0.

`make test-asan` runs the same mount tests against a daemon built with AddressSanitizer and UBSan, with
leak checking on. All of the above passed on Linux 6.18 with gcc 13 and no warnings under
`-Wall -Wextra -Wpedantic -Wshadow -Wconversion`.

## How it fits together

```
 your process ── syscall ──► kernel VFS ──► fuse driver ──► /dev/fuse ──► bbfs (read request)
                                                                           │  do it on the backing dir
 your process ◄── result ─── kernel VFS ◄── fuse driver ◄── /dev/fuse ◄────┘  (write reply)
```

| File | What it does |
|------|--------------|
| `src/main.c` | Parses arguments, opens `/dev/fuse`, calls `mount("fuse.bbfs", ..., "fd=N,rootmode=40000,user_id=0,group_id=0,default_permissions")`, forks into the background, and runs the `ppoll`/`read`/dispatch loop. |
| `src/ops.c` | One handler per opcode (34 of them). Each decodes `fuse_in_header` plus the opcode's argument struct, does the operation with `*at()` syscalls, and replies with `fuse_out_header` plus a payload. |
| `src/nodes.c` | The nodeid table: two hash indexes (by nodeid and by `(st_dev, st_ino)`), with kernel lookup counts. |
| `src/log.c` | The "Big Brother" log: one line per request, showing the node's current path. |

## What this project teaches

**1. The kernel names files by nodeid, not by path.** Each successful LOOKUP (and MKDIR, CREATE, LINK and
so on) hands the kernel a 64-bit nodeid and adds one to that node's **lookup count**. Later the kernel
returns those references with FORGET or BATCH_FORGET. A node may only be freed when its count reaches
zero. Free it too early and the kernel gets ESTALE on a file it still uses; free it too late and memory and
file descriptors leak. libfuse's high-level API hides all of this behind paths.

**2. Pin inodes, not paths.** Each node holds an `O_PATH` fd on its backing inode. As a result:
- A rename needs **no table update**. The fd follows the inode, so names the kernel resolved under a
  renamed directory keep working. The test renames a directory while a file inside it is open.
- A file unlinked while open stays readable and writable through the pinned inode, which is what POSIX
  requires.
- Hard links share one nodeid, because nodes are found by `(st_dev, st_ino)`. The kernel then reports the
  same `st_ino` for both names.
- The log shows a node's **current** path by reading the `/proc/self/fd/N` symlink. `GETATTR /after/f`
  appears in the log after a `rename(before, after)`.

Most syscalls take the O_PATH fd as a directory fd (`openat`, `mkdirat`, `renameat2`, `fchownat`,
`readlinkat`, `utimensat` with `AT_EMPTY_PATH`). The ones that need a real file (`open`, `chmod`,
`truncate`, xattrs, `link`) go through `/proc/self/fd/N`, which re-opens the inode itself rather than
re-resolving a path.

**3. Wire-protocol details that libfuse normally handles.**
- Replies carry `-errno` in `fuse_out_header.error`. Replying ENOSYS to most optional opcodes makes the
  kernel stop sending them. Features are also switched on or off in INIT: bbfs doesn't ask for
  `FUSE_POSIX_LOCKS`, so the kernel handles file locks locally and never sends GETLK or SETLK.
- FORGET, BATCH_FORGET and INTERRUPT must get **no** reply.
- Argument structs change size between protocol versions. bbfs never negotiates `FUSE_SETXATTR_EXT`, so
  SETXATTR arrives with the old 8-byte header (`FUSE_COMPAT_SETXATTR_IN_SIZE`), not
  `sizeof(struct fuse_setxattr_in)`. Use the wrong size and xattr names come out shifted by 8 bytes.
- READDIR replies are packed `fuse_dirent`s padded to 8 bytes. When the next entry doesn't fit, it must
  be **kept for the next call** instead of dropped. Each entry's `off` is the `telldir()` cookie to resume
  from, and when the kernel asks for a different offset (`rewinddir`), the daemon `seekdir`s there.
- GETXATTR and LISTXATTR are two-step: size 0 means "how big is it?", and a real size gets the data or
  ERANGE.

**4. Daemon pitfalls.**
- **umask.** The kernel has already applied the caller's umask to the mode it sends, so the daemon calls
  `umask(0)` to avoid masking twice. A test creates a file with mode 0666 under umask 0 and checks the
  backing file is 0666.
- **Deadlock on yourself.** The daemon is the only thing answering requests on the mount, and it handles
  them one at a time. If it wrote its own log into the mount, that write would wait for a reply only the
  daemon can give. bbfs refuses to start when the log path is inside the mountpoint.
- **Lost signals.** Checking a `stop` flag and then blocking in `read()` leaves a gap where a signal is
  missed. bbfs keeps the signals blocked and only unblocks them inside `ppoll()`.
- **Mounting on top of the source.** The root is opened *before* `mount()`, so `bbfs dir dir` works: the
  fd still points at the directory underneath the new mount. I checked this by hand: data appended
  through the mount was there in the directory after unmounting.

## What testing caught

- To check that the tests could detect real bugs, I broke the code on purpose. Losing the pending READDIR
  entry was caught by the 600-entry test. **Not incrementing the lookup count was not caught at first.**
  The kernel FORGETs each inode's whole count in one go when it evicts the inode, so nothing goes wrong
  while the cache is warm. The fix was a test that writes to `/proc/sys/vm/drop_caches` to force
  eviction, then checks that files still resolve and that at exit only a handful of nodes remain, not
  hundreds. A version that never frees nodes now fails with 1,433 nodes left over.
- Leaving `O_EXCL` out of CREATE is not caught, and no single-threaded test could catch it. The kernel
  does a LOOKUP first and answers EEXIST itself, so the flag only matters when another process creates
  the file between that LOOKUP and the CREATE.
- The first run of the log test failed because the test's file reader stopped at 64 KiB, and after
  `cp -a` the log is much bigger. That was a bug in the test, not in bbfs.

## Limits

- Single-threaded: requests are handled one at a time. One slow backing operation (an NFS backing dir,
  say) stalls the whole mount. libfuse's multi-threaded loop exists for this.
- No writeback cache, no READDIRPLUS, no splice, and no `max_pages` above the default 128 KiB. Each of
  these is a FUSE_INIT flag to turn on and a new failure mode to learn.
- Access checks are done by the kernel (`default_permissions`), and the daemon runs as root. With
  `allow_other` and without `default_permissions`, the daemon would need to act on behalf of the caller
  (`h->uid`/`h->gid` from the header, e.g. with `setfsuid`). That isn't implemented.
- If the backing tree contains other mounts, two files can report the same `st_ino`: nodes are keyed by
  `(dev, ino)`, but only `ino` reaches the kernel.
- Mounting without root (as a user-namespace owner with `unshare -Urm`) was not tested here, because
  `/dev/fuse` in the build environment is root-only.
