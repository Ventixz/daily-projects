# Learning: a FUSE filesystem in C, without libfuse

**Source:** "Write a FUSE Filesystem" by Joseph J. Pfeiffer (New Mexico State University), listed in the C/C++
section of [practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial builds the *Big Brother File System* (BBFS): a filesystem that mirrors an existing directory and
logs every call the kernel makes to it. The tutorial site couldn't be reached from the build environment (the
proxy refused the host), so this project builds the same thing from the tutorial's idea, not its text or code.
The tutorial uses libfuse. This version doesn't: it talks to the kernel through `/dev/fuse` directly, using only
`<linux/fuse.h>` and the C library.

> Written by the daily-project routine (Claude), not by the repo owner.

## What it does

```sh
sudo ./bbfs -l bbfs.log ~/notes /mnt/spy     # /mnt/spy now shows the files in ~/notes
cd /mnt/spy && echo hi > notes.txt && cat notes.txt && mv notes.txt kept.txt && rm kept.txt
sudo umount /mnt/spy
```

Every change goes through to `~/notes`. Every request the kernel sent shows up in `bbfs.log`, one line each:

```
INIT         #2 pid=0 kernel=7.45 flags=0x73fffffb -> 7.39 max_write=131072
LOOKUP       #6 pid=2436 path="/" name="notes.txt" -> ENOENT
CREATE       #8 pid=2436 path="/" name="notes.txt" flags=w mode=0100644 fh=1 -> node=2 mode=0100644
FLUSH        #10 pid=2436 path="/notes.txt" fh=1 -> 0
GETXATTR     #12 pid=2436 path="/notes.txt" name="security.capability" size=0 -> ENODATA
WRITE        #14 pid=2436 path="/notes.txt" fh=1 off=0 size=3 -> 3 bytes
FLUSH        #16 pid=2436 path="/notes.txt" fh=1 -> 0
RELEASE      #18 pid=0 path="/notes.txt" fh=1 -> 0
OPEN         #22 pid=2467 path="/notes.txt" flags=r -> fh=1
READ         #26 pid=2467 path="/notes.txt" fh=1 off=0 size=4096 -> 3 bytes
RELEASE      #30 pid=0 path="/notes.txt" fh=1 -> 0
LOOKUP       #32 pid=2468 path="/" name="kept.txt" -> ENOENT
RENAME2      #34 pid=2468 path="/" from="notes.txt" todir="/" to="kept.txt" flags=0x1 -> 0
UNLINK       #40 pid=2469 path="/" name="kept.txt" -> 0
FORGET       #42 pid=0 node=2 nlookup=1 (freed)
```

(A few GETATTR lines are cut from that excerpt.) It answers 34 kinds of request: lookups, attributes, chmod/chown/
truncate/utimens, files, directories, hard and symbolic links, device nodes and FIFOs, rename including
`RENAME_NOREPLACE` and `RENAME_EXCHANGE`, fsync, statfs and extended attributes. Anything else gets `ENOSYS`.

## Run it

Linux only, and it needs root, because it mounts with `mount(2)` itself (see "Not covered"). On Windows 11, use
WSL 2: `wsl --install -d Ubuntu`, then inside Ubuntu `sudo apt install build-essential` and carry on below. WSL 2
kernels have FUSE built in.

```sh
make                                    # builds ./bbfs and the two test programs, no dependencies
sudo ./bbfs ROOTDIR MOUNTPOINT          # returns once mounted; the daemon keeps running in the background
sudo ./bbfs -f ROOTDIR MOUNTPOINT       # stay in the foreground; Ctrl-C unmounts
sudo umount MOUNTPOINT
make test                               # unit tests, then (as root) the mount tests; about 2 s
sudo make asan                          # the same under AddressSanitizer and UBSan
```

Options: `-l FILE` (log file, default `./bbfs.log`), `-q` (no log), `-t SECONDS` (how long the kernel may cache
names and attributes, default 1), `-o allow_other` (let other users in).

## Layout

| File | What it holds |
|---|---|
| `src/main.c` | Arguments, the mount, detaching, and the read-a-request / handle-it loop. Refuses a mount point inside the root. |
| `src/bbfs.c` | `bbfs_handle()`: takes one raw request, does the real operation, sends one reply and writes one log line. Every handler is here. |
| `src/nodes.c` | The node table: node id → O_PATH descriptor, plus a second index by (device, inode) so hard links share a node. |
| `tests/unit.c` | 98 checks with no mount. Hand-built requests go into `bbfs_handle()` and a fake `send()` catches the replies. |
| `tests/fs_test.c` | 111 checks with ordinary system calls on a live mount, each checked against the real directory underneath. |
| `tests/run.sh` | Mounts for real and runs `fs_test`, copies `/usr/include/linux` in and compares it, checks the log, background mode, SIGTERM, and the refusals. 51 checks. |

## What I learned

**1. FUSE is just a file you read requests from.** Without libfuse, the whole program comes down to this:
open `/dev/fuse`, pass the descriptor to `mount("bbfs", dir, "fuse.bbfs", 0, "fd=3,rootmode=40000,...")`, then
loop: `read()` returns exactly one request (a `fuse_in_header` plus a body that depends on the opcode), and you
`writev()` back one reply (a `fuse_out_header` with the same `unique` and a negative errno or 0, plus a body).
FORGET and INTERRUPT are the only requests that never get a reply. The first request is always INIT, where both
sides agree on a protocol version. This kernel offered 7.45, and we answered 7.39, the version in our header.
Older kernels send a shorter INIT, so the code reads only the first 16 bytes.

**2. The kernel never sends paths. It sends node ids, and it counts them.** The tutorial uses libfuse's
high-level API, which hands you a path string. Under that API, libfuse keeps a table of node ids for you. Here
I had to build that table myself. Every reply that carries an entry (LOOKUP, CREATE, MKDIR, MKNOD, SYMLINK,
LINK) gives the kernel one more reference to a node id, and FORGET gives `n` back. Only at zero may the node be
freed. Each node holds an `O_PATH` descriptor on the real file instead of a path. That means:

- A file renamed *underneath* the mount (in the real directory, behind the kernel's back) keeps working through
  an already-open descriptor. A test covers this. A path-based table would point at the old name.
- Hard links get the same node: lookups are deduplicated on (st_dev, st_ino). `stat` through the mount shows
  the same inode number for both names, and the same inode number as the real file.
- A file unlinked while open stays readable and writable through the mount, because the descriptor keeps the
  inode alive. That's the normal Unix behaviour, and it comes for free.

To do I/O, an `O_PATH` descriptor gets reopened through `/proc/self/fd/N`. The same trick lets `linkat` make a
hard link from a descriptor without `CAP_DAC_READ_SEARCH`.

**3. A reply can be thrown away, and then the reference must be undone.** If a process is killed while the
kernel waits for our answer, the kernel forgets the request, and our reply's `write()` fails with `ENOENT`. If that
reply was a LOOKUP, the kernel never counted the reference, so it will never FORGET it, and the node leaks. The
reply code checks for exactly that and takes the reference back. The unit tests cover it with a fake `send()`
that pretends the kernel dropped the reply. When I disabled the check, two tests failed.

**4. READDIR offsets are the directory's own cookies, and an entry that doesn't fit must not be lost.** The
kernel asks "entries from offset X, up to N bytes". The offsets we hand out are `d_off` from `readdir()`, the
same cookies `telldir`/`seekdir` use, so the kernel can restart from any of them. The trap: `readdir()` already
returned the entry that didn't fit in this reply. If you drop it, that file silently vanishes from `ls`. The
code keeps a copy for the next call and falls back to `seekdir()` if `malloc` fails. The test lists 300 files
with a 100-byte buffer, which forces more than 100 calls. I disabled the copy, and the fallback kept it correct;
I disabled both, and the test caught the missing files.

**5. The umask gets applied twice unless the daemon sets its own to 0.** The kernel has already applied the
caller's umask to every mode it sends. If the daemon then calls `mkdir()` with its own umask of 022, a user with
umask 002 gets 0755 directories instead of 0775. My first umask test missed this because it used umasks 022 and
077, which already mask everything 022 does. I added a case with umask 002, and then the bug showed up when I
put it back.

**6. A root daemon needs `default_permissions`, or anyone can read anything.** Without that mount option, the
kernel does no permission checks of its own and leaves them to the filesystem. The daemon runs as root, so every
`open()` it makes succeeds. With `default_permissions`, the kernel checks mode bits against the attributes we
report. The permission test, running as `nobody`, fails without it. A related detail: files created through the
mount would belong to root, so the daemon `chown`s them to the uid/gid in the request header, except for the
group in a setgid directory, where the new file should keep the directory's group.

**7. A mount point inside the root is a deadlock, and a hard one.** To answer a lookup under the mount point,
the daemon looks the name up in the real directory. That crosses into the FUSE mount, which sends a request to
the daemon, which is busy waiting for itself. I tried it with the guard removed: `ls` went into uninterruptible
sleep (state `D`), `timeout 5` couldn't kill it, and the only way out was `kill -9` on the daemon. So `bbfs`
refuses a mount point strictly inside the root. Mounting *on* the root itself is fine and tested: the daemon
holds a descriptor on the directory underneath and never walks through the mount point.

**8. The log shows what the kernel really does.** `echo hi > f` is LOOKUP (fails), CREATE (create and open in
one step), FLUSH, a GETXATTR of `security.capability` (before a write, the kernel checks whether it must clear
file capabilities), WRITE, FLUSH, RELEASE. There is a FLUSH on every `close()` of every duplicate descriptor,
but only one RELEASE, and it arrives asynchronously with `pid=0`. Today's `mv` sends RENAME2 with
`RENAME_NOREPLACE` (`flags=0x1`) after a LOOKUP shows the target doesn't exist. Names are logged with control
characters escaped, so a file called `"a\nGETATTR #1"` can't forge a log line.

**9. Making the handler a function made it testable.** `bbfs_handle(fs, buf, len)` never touches `/dev/fuse`;
replies go through a `send` callback. So the unit tests can send requests the real kernel never would: names
with no terminating NUL, `..`, a WRITE claiming more bytes than it carries, node ids and file handles that were
never handed out, and opcodes we don't implement. The mount tests then check the parts only a real kernel
exercises: 5 MiB in odd-sized writes split into 128 KiB requests, holes, `O_APPEND`, `mmap`, rename flags,
xattrs, four writers at once, and permissions as another user. Everything also runs clean under ASan and UBSan.
I broke six things on purpose (the readdir copy, the dropped-reply undo, `default_permissions`, `umask(0)`, the
chown, and the deadlock guard) to check that a test catches each one.

## Not covered

- **Unprivileged mounting.** libfuse mounts as a normal user by running the setuid `fusermount3` helper, which
  calls `mount(2)` and passes the `/dev/fuse` descriptor back over a Unix socket (`SCM_RIGHTS`). This version
  calls `mount(2)` itself, so it needs root.
- **Threads.** One request at a time, so a slow `read()` on the real disk blocks everyone. libfuse can run a
  pool of worker threads; then INTERRUPT matters and the node table needs a lock.
- **READDIRPLUS, the writeback cache, splice, and file locks.** These are speed features, except locks: the
  kernel gets `ENOSYS` for locks and then handles them locally, which is fine for one machine.
- **Many inodes.** Each inode the kernel remembers costs an open descriptor. The daemon raises its descriptor
  limit to the hard maximum, but a `find` over millions of files could still run out before the kernel
  forgets them.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Built after the idea of [Write a FUSE Filesystem](https://www.cs.nmsu.edu/~pfeiffer/fuse-tutorial/) by Joseph J. Pfeiffer.
