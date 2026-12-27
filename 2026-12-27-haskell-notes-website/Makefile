GHC = ghc
GHCFLAGS = -Wall -isrc -threaded -j4

.PHONY: all build test clean

all: build

build:
	mkdir -p bin build/app
	$(GHC) $(GHCFLAGS) -O1 -outputdir build/app -o bin/notes app/Main.hs

test:
	mkdir -p bin build/test
	$(GHC) $(GHCFLAGS) -O0 -itest -outputdir build/test -o bin/spec test/Spec.hs
	./bin/spec

clean:
	rm -rf bin build
