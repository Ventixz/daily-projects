SRC  := $(wildcard src/rampage/*.java)
TEST := $(wildcard test/rampage/*.java)
JAVAC := javac --release 21 -Xlint:all,-serial -Werror

run: build/game.done
	java -cp build/game rampage.Main $(ARGS)

# The .done files are written last, so a build that failed halfway is never taken for a finished one.
build/game.done: $(SRC) $(wildcard levels/*.txt)
	rm -rf build/game $@ && mkdir -p build/game/levels
	$(JAVAC) -d build/game $(SRC)
	cp levels/*.txt build/game/levels/
	touch $@

build/test.done: build/game.done $(TEST)
	rm -rf build/test $@ && mkdir -p build/test
	$(JAVAC) -cp build/game -d build/test $(TEST)
	touch $@

test: build/test.done
	java -ea -cp build/game:build/test rampage.Tests $(ARGS)

clean:
	rm -rf build

.PHONY: run test clean
