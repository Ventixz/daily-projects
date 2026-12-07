CC       ?= cc
CFLAGS   ?= -std=c11 -O2 -g -Wall -Wextra -Wpedantic -Wshadow -Wconversion -Wno-sign-conversion
FUSE_CFLAGS := $(shell pkg-config --cflags fuse3)
FUSE_LIBS   := $(shell pkg-config --libs fuse3)

SRC  = src/ops.c src/log.c
HDR  = src/ops.h src/log.h

all: bbfs

bbfs: $(SRC) src/main.c $(HDR)
	$(CC) $(CFLAGS) $(FUSE_CFLAGS) -o $@ $(SRC) src/main.c $(FUSE_LIBS)

tests/unit_tests: $(SRC) $(HDR) tests/unit_tests.c tests/check.h
	$(CC) $(CFLAGS) $(FUSE_CFLAGS) -Isrc -o $@ $(SRC) tests/unit_tests.c $(FUSE_LIBS)

tests/fs_tests: tests/fs_tests.c tests/check.h
	$(CC) $(CFLAGS) -pthread -o $@ tests/fs_tests.c

# fs_tests mounts a real FUSE filesystem: it needs /dev/fuse and fusermount3.
test: bbfs tests/unit_tests tests/fs_tests
	./tests/unit_tests
	./tests/fs_tests ./bbfs

# Same, built with AddressSanitizer + UndefinedBehaviorSanitizer.
test-asan:
	$(MAKE) clean
	$(MAKE) test CFLAGS="$(CFLAGS) -O1 -fsanitize=address,undefined -fno-omit-frame-pointer"

clean:
	rm -f bbfs tests/unit_tests tests/fs_tests

.PHONY: all test test-asan clean
