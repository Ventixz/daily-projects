#!/usr/bin/env bash
# run.sh - mount bbfs for real and test it. Needs root and /dev/fuse.
set -u
cd "$(dirname "$0")/.."

if [ "$(id -u)" -ne 0 ] || [ ! -c /dev/fuse ]; then
    echo "run.sh: skipped (needs root and /dev/fuse)"
    exit 0
fi

pass=0
fail=0
ok()  { pass=$((pass + 1)); }
bad() { fail=$((fail + 1)); echo "FAIL: $*" >&2; }
check() { if eval "$1"; then ok; else bad "$2"; fi; }

T=$(mktemp -d /tmp/bbfs-e2e-XXXXXX)
chmod 755 "$T"
mkdir "$T/root" "$T/mnt"
chmod 755 "$T/root"
LOG="$T/bbfs.log"

mounted() { grep -q " $1 fuse.bbfs " /proc/mounts; }
wait_gone() { for _ in $(seq 50); do kill -0 "$1" 2>/dev/null || return 0; sleep 0.1; done; return 1; }
cleanup() { umount -l "$T/mnt" 2>/dev/null; umount -l "$T/root" 2>/dev/null; rm -rf "$T"; }
trap cleanup EXIT

# --- the main run: syscall tests, then copying a real tree in and out -------
./bbfs -f -t 0 -o allow_other -l "$LOG" "$T/root" "$T/mnt" &
PID=$!
for _ in $(seq 50); do mounted "$T/mnt" && break; sleep 0.1; done
check 'mounted "$T/mnt"' "filesystem did not mount"

./tests/fs_test "$T/mnt" "$T/root" || bad "fs_test reported failures"

cp -a src tests Makefile "$T/mnt/" 2>/dev/null
mkdir -p "$T/mnt/linux-headers"
cp -a /usr/include/linux/. "$T/mnt/linux-headers/"
check 'diff -r src "$T/root/src" >/dev/null && diff -r /usr/include/linux "$T/root/linux-headers" >/dev/null' \
    "tree copied through the mount differs underneath"
check '[ "$(tar -C "$T/mnt" -cf - linux-headers | sha256sum)" = "$(tar -C "$T/root" -cf - linux-headers | sha256sum)" ]' \
    "tar of the tree differs between mount and root"
check '[ "$(find "$T/mnt/linux-headers" | wc -l)" = "$(find "$T/root/linux-headers" | wc -l)" ]' \
    "find sees a different number of entries"
rm -rf "$T/mnt/linux-headers"
check '[ ! -e "$T/root/linux-headers" ]' "rm -rf through the mount left files behind"

umount "$T/mnt"
check 'wait_gone $PID' "daemon did not exit after umount"
wait $PID 2>/dev/null
check '[ $? -eq 0 ]' "daemon exit status was not 0"

# --- the log ------------------------------------------------------------------
for op in INIT LOOKUP GETATTR SETATTR READLINK SYMLINK MKNOD MKDIR UNLINK RMDIR \
          RENAME LINK OPEN READ WRITE STATFS RELEASE FSYNC SETXATTR GETXATTR \
          LISTXATTR REMOVEXATTR FLUSH OPENDIR READDIR RELEASEDIR FSYNCDIR CREATE FORGET; do
    check "grep -q '^$op ' '$LOG'" "log has no $op line"
done
check "grep -q 'RENAME2 .*flags=0x2' '$LOG'" "RENAME_EXCHANGE not logged"
check "grep -q 'path=\"/wandered.txt\" fh=' '$LOG'" "log path did not follow a rename made underneath"
check "! grep -v -E '^(# bbfs: |[A-Z_0-9]+ +#[0-9]+ pid=[0-9]+)' '$LOG' | grep -q ." \
    "log has a line in an unexpected format"
check "[ \$(grep -c '^INIT ' '$LOG') -eq 1 ]" "INIT should appear exactly once"

# --- background mode, SIGTERM -------------------------------------------------
./bbfs -q "$T/root" "$T/mnt"
check '[ $? -eq 0 ] && mounted "$T/mnt"' "background mode: not mounted when bbfs returned"
check '[ -f "$T/mnt/hello.txt" ]' "background mode: files not visible"
umount "$T/mnt"

./bbfs -f -q "$T/root" "$T/mnt" &
PID=$!
for _ in $(seq 50); do mounted "$T/mnt" && break; sleep 0.1; done
kill -TERM $PID
check 'wait_gone $PID' "SIGTERM did not stop the daemon"
check '! mounted "$T/mnt"' "SIGTERM left the filesystem mounted"

# --- mounting on top of the root itself is allowed ---------------------------
./bbfs -q "$T/root" "$T/root"
check 'mounted "$T/root" && [ "$(cat "$T/root/hello.txt")" = "hello through fuse" ]' \
    "mounting over the root itself failed"
echo over > "$T/root/over.txt"
umount "$T/root"
check '[ "$(cat "$T/root/over.txt")" = "over" ]' "write through an over-mount was lost"

# --- refusals -----------------------------------------------------------------
mkdir -p "$T/root/inner"
out=$(./bbfs -q "$T/root" "$T/root/inner" 2>&1)
check '[ $? -ne 0 ] && [[ "$out" == *deadlock* ]] && ! mounted "$T/root/inner"' \
    "mount point inside the root was not refused"
./bbfs -q "$T/nope" "$T/mnt" 2>/dev/null
check '[ $? -eq 1 ]' "missing root should exit 1"
./bbfs -q "$T/root" 2>/dev/null
check '[ $? -eq 2 ]' "missing argument should exit 2"
./bbfs -t abc "$T/root" "$T/mnt" 2>/dev/null
check '[ $? -eq 2 ]' "bad timeout should exit 2"
check '! mounted "$T/mnt"' "a refused run left something mounted"

echo "run.sh: $pass checks, $fail failed"
[ "$fail" -eq 0 ]
