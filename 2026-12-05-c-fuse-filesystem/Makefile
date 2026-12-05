CC      ?= cc
CFLAGS  ?= -O2 -g
CFLAGS  += -std=c11 -Wall -Wextra -Wpedantic -Wshadow -Wconversion -Wno-sign-conversion
SRC      = src/main.c src/ops.c src/nodes.c src/log.c

all: bbfs

bbfs: $(SRC) src/bbfs.h
	$(CC) $(CFLAGS) -o $@ $(SRC)

# Same daemon built with AddressSanitizer + UBSan, for the test run below.
bbfs-asan: $(SRC) src/bbfs.h
	$(CC) $(CFLAGS) -O1 -fsanitize=address,undefined -fno-omit-frame-pointer -o $@ $(SRC)

tests/test_nodes: tests/test_nodes.c src/nodes.c src/bbfs.h
	$(CC) $(CFLAGS) -fsanitize=address,undefined -o $@ tests/test_nodes.c src/nodes.c

tests/test_mount: tests/test_mount.c
	$(CC) $(CFLAGS) -Wno-format-truncation -o $@ tests/test_mount.c

# test_nodes runs anywhere; test_mount mounts a real filesystem, so it needs
# root (or CAP_SYS_ADMIN) and /dev/fuse, and exits 77 ("skipped") otherwise.
test: bbfs tests/test_nodes tests/test_mount
	./tests/test_nodes
	./tests/test_mount ./bbfs

test-asan: bbfs-asan tests/test_mount
	ASAN_OPTIONS=detect_leaks=1 ./tests/test_mount ./bbfs-asan

clean:
	rm -f bbfs bbfs-asan tests/test_nodes tests/test_mount

.PHONY: all test test-asan clean
