CXX      ?= g++
CXXFLAGS ?= -O2 -g
WARN      = -std=c++17 -Wall -Wextra -Wconversion -Wshadow -Werror
# Room above clang's default limit of about a million constant evaluation steps.
DEEP     := $(shell $(CXX) --version | grep -qi clang && echo -fconstexpr-steps=200000000)
HEADERS   = src/engine.hpp src/text.hpp

.PHONY: play test unit playtest sanitize balance clean
play:
	./play

# The two halves are independent: make -j2 test runs them side by side.
test: unit playtest
unit: build/tests
	./build/tests
playtest: build/driver
	bash tests/play_test.sh

build/tests: tests/tests.cpp $(HEADERS) | build
	$(CXX) $(WARN) $(DEEP) $(CXXFLAGS) $< -o $@
build/driver: tools/driver.cpp $(HEADERS) | build
	$(CXX) $(WARN) $(DEEP) $(CXXFLAGS) $< -o $@
build:
	mkdir -p $@

sanitize: | build
	$(CXX) $(WARN) $(DEEP) -O1 -g -fsanitize=address,undefined -fno-sanitize-recover=all tests/tests.cpp -o build/tests-san
	./build/tests-san

balance: build/driver
	./build/driver --balance

clean:
	rm -rf build
