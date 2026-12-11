CC      ?= cc
CFLAGS  ?= -O2 -g
CFLAGS  += -std=c11 -Wall -Wextra -Wshadow -Wconversion -Wno-sign-conversion
SRC      = src/bbfs.c src/nodes.c

all: bbfs tests/unit tests/fs_test

bbfs: src/main.c $(SRC) src/bbfs.h src/nodes.h
	$(CC) $(CFLAGS) -o $@ src/main.c $(SRC)

tests/unit: tests/unit.c $(SRC) src/bbfs.h src/nodes.h
	$(CC) $(CFLAGS) -Isrc -o $@ tests/unit.c $(SRC)

tests/fs_test: tests/fs_test.c
	$(CC) $(CFLAGS) -o $@ tests/fs_test.c

# Unit tests run anywhere. The mount tests need root and /dev/fuse.
test: all
	./tests/unit
	./tests/run.sh

asan:
	$(MAKE) clean
	$(MAKE) test CFLAGS="-O1 -g -fsanitize=address,undefined -fno-omit-frame-pointer"

clean:
	rm -f bbfs tests/unit tests/fs_test

.PHONY: all test asan clean
