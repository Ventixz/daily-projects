// One turn of the game. Compiling this file plays it.
//
//   CRUSH_STATE_FILE  the save file, wrapped in a raw string literal (absent: a new game)
//   CRUSH_KEY         the key that was pressed, as a character code
//   CRUSH_SEED        seed for a new game (absent: the time of compilation)
//   CRUSH_COLOR       0 for plain text
//
// The results are two constants in their own sections of the object file. `play` copies them
// out with objcopy, so nothing here ever has to be linked or run.
#include "text.hpp"

#ifndef CRUSH_COLOR
#define CRUSH_COLOR 1
#endif

using namespace crush;

#ifdef CRUSH_STATE_FILE

constexpr char kInput[] =
#include CRUSH_STATE_FILE
    ;
constexpr Parsed kParsed = parse_state(kInput, static_cast<int>(sizeof kInput) - 1);

static_assert(kParsed.error != Error::syntax, "save file: not in the expected format");
static_assert(kParsed.error != Error::number, "save file: malformed number");
static_assert(kParsed.error != Error::range, "save file: number out of range");
static_assert(kParsed.error != Error::gem, "save file: unknown gem on the board");
static_assert(kParsed.error != Error::trailing, "save file: extra text after the board");
static_assert(kParsed.error != Error::has_match, "save file: the board already has a match");
static_assert(kParsed.error != Error::no_moves, "save file: the board has no moves");
static_assert(kParsed.error != Error::goal_met, "save file: the level is already finished");

// After a failed assertion, step a dummy game: one clear message beats fifty more.
constexpr State kBefore = kParsed.error == Error::none ? kParsed.state : start_game(0).state;
constexpr Turn kTurn = step(kBefore, CRUSH_KEY);

#else

#ifndef CRUSH_SEED
constexpr std::uint32_t hash(const char* s) {  // FNV-1a
    std::uint32_t h = 2166136261u;
    for (; *s != 0; ++s) h = (h ^ static_cast<unsigned char>(*s)) * 16777619u;
    return h;
}
#define CRUSH_SEED hash(__DATE__ " " __TIME__)  // the only clock a compiler has
#endif
constexpr Turn kTurn = start_game(CRUSH_SEED);
constexpr State kBefore = kTurn.state;

#endif

template <class Out>
constexpr Out frames() {
    Out out;
    write_frames(out, kTurn, kBefore.level, kBefore.moves - 1, CRUSH_COLOR != 0);
    return out;
}

template <class Out>
constexpr Out state() {
    Out out;
    write_state(out, kTurn.state);
    return out;
}

// Just the characters, without Text's size field, so the section holds nothing else.
template <int N>
struct Bytes {
    char data[N] = {};
};

template <int N>
constexpr Bytes<N> bytes(const Text<N>& t) {
    Bytes<N> b;
    for (int i = 0; i < N; ++i) b.data[i] = t.data[i];
    return b;
}

constexpr int kFramesSize = frames<Counter>().size;
constexpr int kStateSize = state<Counter>().size;

[[gnu::used, gnu::section(".crush.frames")]] constexpr Bytes<kFramesSize> kFrames =
    bytes(frames<Text<kFramesSize>>());
[[gnu::used, gnu::section(".crush.state")]] constexpr Bytes<kStateSize> kState =
    bytes(state<Text<kStateSize>>());

#ifdef CRUSH_MAIN
// The tutorial's way of getting the results out: a program that can only print them.
#include <unistd.h>
int main(int argc, char**) {
    return argc > 1 ? write(1, kState.data, kStateSize) != kStateSize
                    : write(1, kFrames.data, kFramesSize) != kFramesSize;
}
#endif
