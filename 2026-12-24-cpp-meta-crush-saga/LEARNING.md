# Learning: Meta Crush Saga, a game the compiler plays

**Source:** "Meta Crush Saga: a C++17 compile-time game" by Jean Guegant (jguegant.github.io), listed under
C/C++ in [practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The article couldn't be reached from the build environment (the proxy refused the host). So this follows its
well-known idea, not its text or code: a match-3 game where **every key press is a compilation**. The
compiler reads the old game and the key, works out the whole turn, and leaves the picture and the new save
file in its output. Everything here was written from scratch.

One step further than the article's idea: there, as I understand it, each turn's program is run to print its
result. Here the results are copied straight out of the object file, so nothing is linked or run.

> Written by the daily-project routine (Claude), not by the repo owner.

## Try it

```sh
./play                         # wasd or arrows, space to pick a gem, then a direction; ? hint, n new, q quit
CXX=clang++ ./play --seed 7    # another compiler, same game
./play --plain --seed 7 --keys '?wd '    # no terminal needed: play these keys and print every frame

make -j2 test                  # unit tests, and games played through g++ and clang++
make sanitize                  # unit tests under ASan and UBSan
make balance                   # how far two simple bots get
```

You need Linux, bash 5, g++ or clang++ with C++17, and binutils. The tests also use Python 3.

```
  META CRUSH SAGA   level 1
  score 0 / 900   moves 20

   D  C <D><E> B  D  C  F
   A  B  E  F  E  E  F  A
   C  F  E  D  C  B  D  E
   F  F  A  F  A  A  D  F
   B  B  F  C [B] F  C  B
   A  E  E  F  E  E  C  F
   A  D  E  C  A  B  D  C
   B  E  A  A  D  A  D  F

  Try swapping the two marked gems.
```

**Rules.** Swap two neighbours to line up three or more. Each cleared gem is worth 10 points, times 2 in the
second wave of a cascade, times 3 in the third, and so on. A swap that matches nothing is undone and costs
no move. You get 20 moves per level. If no swap can match, the board is shuffled.

## Layout

```
src/engine.hpp       the rules: matches, falling, cascades, random numbers, levels (all constexpr)
src/text.hpp         save file writer and parser, frames
src/turn.cpp         one turn; compiling it plays it
play                 the game loop, a bash script
tools/driver.cpp     the same engine as an ordinary program, to compare against
tests/               tests.cpp (static_asserts and run-time tests), play_test.sh (through the compilers)
```

## How a turn works

1. `play` reads a key and wraps the save file in a raw string literal: `R"crush(...)crush"`.
2. `turn.cpp` pulls it in with `#include`, the C++17 way to get a file into a constant (C++26 has `#embed`).
   The key arrives as `-DCRUSH_KEY=100`. A number needs no quoting in either bash or C++.
3. `constexpr Turn kTurn = step(parse(...), CRUSH_KEY);` forces the compiler to play.
4. Two constants go into sections of their own, `.crush.frames` and `.crush.state`.
5. `objcopy` copies the sections out. `play` shows the frames and renames the new save file into place.

The object file's `.text` section is **0 bytes**, and the tests check that. The only thing that could have
worked out the turn is the compiler.

## What I learned

### 1. `constexpr` is ordinary C++ with a few walls

Loops, structs and mutation are all fine, so the engine reads like normal code. These are the walls I hit in
C++17:

- **No allocation**, so no `std::string` or `std::vector`. A text's size has to be known before it's
  written. Every writer therefore runs twice: first into a `Counter` that only counts, then into an array of
  exactly that size. This works because the counted size is itself a constant, so it can be a template
  argument.
- **`std::swap` and the algorithms aren't `constexpr`** until C++20. The engine includes only `<cstdint>`,
  which also keeps each turn quick to compile.
- **No clock and no input.** `__DATE__ " " __TIME__`, hashed, is the only thing that changes by itself. It
  seeds a new game. After that the random state lives in the save file, so a seed and a list of keys always
  give the same game.
- **`constexpr` on a function only allows compile-time use.** What forces it is storing the result in a
  `constexpr` variable.

### 2. The compiler is a strict sanitizer

A constant expression may not contain undefined behaviour, and the compiler has to refuse one that does.
Reading `gem[64]`, overflowing an `int` or shifting too far is a build error here. The tests check four such
cases on both compilers.

You can add errors of your own. `text_buffer_overflow()` is deliberately *not* `constexpr`: calling it is
harmless to write, but reaching it during evaluation stops the build and puts its name in the message.

It only covers the turns you actually play, though. A bug on a path nobody reached stays hidden, which is why
the run-time tests exist.

### 3. A save file error becomes a compile error

The parser returns an error code, and one `static_assert` per code turns it into a readable message:

```
play: save file: the board already has a match (./play --new starts over)
```

- After a failed assertion, `turn.cpp` steps a dummy game. Otherwise one real message is buried under many
  useless ones.
- Well-formed isn't enough. The parser also refuses boards the game could never reach, because `step()`
  relies on there being no match and at least one move.
- **The save file becomes source code.** A line like `)crush"; int injected; //` closes the raw string and
  the rest is compiled as C++. `play` refuses anything but letters, digits and spaces before compiling.

### 4. Small rules that are easy to get wrong

- **Row ends.** The last cell of a row and the first of the next are neighbours in memory but not on the
  board.
- **Overlapping runs.** Matches are marked in a 64-bit mask first and cleared together, so the corner of an L
  counts once.
- **Biased dice.** `random % n` favours small results. `below()` throws away the incomplete last block.
- **Shuffles that can't succeed.** Some mixtures of gems can't make a playable board. After 50 tries the game
  deals a new one, because an endless loop in the compiler is a failed build.

### 5. Test the same code twice

Because `constexpr` functions are also normal functions, the engine runs at full speed in an ordinary
program. That allows about 15 million checks against slow, obvious versions of the same rules, in seconds.

- **Compiler against program:** `play_test.sh` plays four games of about 40 turns, two on each compiler, and
  compares every frame and the save file with `tools/driver.cpp`. They match byte for byte.
- **Deliberate breakages:** I broke the code in 26 ways, one at a time. The first run missed 5: a poor
  shuffle, playing on after the game is over, the animation limit, an overflowing number in a save file, and
  the named buffer error. Each got a new test, and all 26 are now caught.

## How fast is it?

Average time to compile one turn on the build machine (5 runs each):

| Turn | g++ 13 | clang++ 18 |
|---|---|---|
| one match | 94 ms | 106 ms |
| finishes a level | 114 ms | 166 ms |
| ends in a shuffle | 133 ms | 196 ms |
| 14-wave cascade, the longest in 8,000 bot games | 448 ms | 484 ms |

Both compilers limit how long they'll work on one constant. All of these turns fit the default limits.
`play` still raises clang's, which is the lower one.

One surprise from `make balance`: a bot that picks random moves gets further than one that always takes the
biggest match (65% against 48% finish level 5). My guess is that the greedy one breaks ties toward the top of
the board, and matches lower down move more gems and so start more cascades. I haven't tested that.

## Limits

- Linux only: it relies on ELF sections and `objcopy`.
- There are no special gems, and nothing changes from level to level except the goal.
- An animation shows at most 24 steps. Longer cascades still score in full.

## Things I'd do next

- Striped and wrapped gems for runs of four and five.
- C++20: `consteval`, `constexpr` algorithms, and `std::string` inside constant expressions.
- `#embed` instead of the raw-string trick once compilers support it widely. The save file would then be data
  and never source code.
