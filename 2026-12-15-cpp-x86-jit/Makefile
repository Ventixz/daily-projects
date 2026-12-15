CXX      ?= g++
CXXFLAGS ?= -std=c++17 -O2 -g -Wall -Wextra -Wpedantic -Werror
LIB      := build/memory_pages.o build/assembler.o build/expr.o
BINS     := build/hello_jit build/callback_jit build/calc build/tests

all: $(BINS)

build:
	mkdir -p build

build/%.o: src/%.cpp src/*.hpp | build
	$(CXX) $(CXXFLAGS) -c $< -o $@

build/tests.o: tests/tests.cpp src/*.hpp | build
	$(CXX) $(CXXFLAGS) -Isrc -c $< -o $@

build/hello_jit: build/hello_jit.o $(LIB)
	$(CXX) $(CXXFLAGS) $^ -o $@
build/callback_jit: build/callback_jit.o $(LIB)
	$(CXX) $(CXXFLAGS) $^ -o $@
build/calc: build/calc.o $(LIB)
	$(CXX) $(CXXFLAGS) $^ -o $@
build/tests: build/tests.o $(LIB)
	$(CXX) $(CXXFLAGS) $^ -o $@

test: all
	./build/tests
	./tests/cli_test.sh

# Same tests under AddressSanitizer + UndefinedBehaviorSanitizer.
sanitize:
	$(MAKE) clean
	$(MAKE) test CXXFLAGS="-std=c++17 -O1 -g -Wall -Wextra -Wpedantic -Werror -fsanitize=address,undefined -fno-sanitize-recover=all"

clean:
	rm -rf build

.PHONY: all test sanitize clean
