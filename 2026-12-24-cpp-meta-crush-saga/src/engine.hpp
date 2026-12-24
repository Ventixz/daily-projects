// The rules of the game. Everything is constexpr C++17, so the same code runs inside the
// compiler (src/turn.cpp) and in an ordinary program (tests/). No standard library beyond
// <cstdint>: C++17's std::swap and algorithms aren't constexpr, and fewer headers means
// faster turns when every turn is a compilation.
#pragma once
#include <cstdint>

namespace crush {

constexpr int kSize = 8;
constexpr int kCells = kSize * kSize;
constexpr int kGems = 6;
constexpr int kMovesPerLevel = 20;
constexpr int kMaxLevel = 99;
constexpr std::uint32_t kMaxScore = 999999;

// ---- random numbers ---------------------------------------------------------------------
// splitmix32: a counter pushed through a mixing function. Every 32-bit seed is fine,
// including 0, which would leave a xorshift generator stuck.
struct Rng {
    std::uint32_t state = 0;

    constexpr std::uint32_t next() {
        std::uint32_t z = (state += 0x9E3779B9u);
        z = (z ^ (z >> 16)) * 0x85EBCA6Bu;
        z = (z ^ (z >> 13)) * 0xC2B2AE35u;
        return z ^ (z >> 16);
    }

    // Uniform in [0, n). Values from the incomplete last block are thrown away, since
    // a plain `next() % n` would favour the small results.
    constexpr int below(int n) {
        const std::uint32_t un = static_cast<std::uint32_t>(n);
        const std::uint32_t skip = (0u - un) % un;  // 2^32 mod n
        std::uint32_t r = next();
        while (r < skip) r = next();
        return static_cast<int>(r % un);
    }
};

// ---- board ------------------------------------------------------------------------------
using Mask = std::uint64_t;  // one bit per cell

constexpr int cell(int row, int col) { return row * kSize + col; }
constexpr Mask bit(int c) { return Mask{1} << c; }

struct Board {
    std::uint8_t gem[kCells] = {};  // 0 is empty, 1..kGems are gems

    constexpr void swap(int a, int b) {
        const std::uint8_t t = gem[a];
        gem[a] = gem[b];
        gem[b] = t;
    }
};

constexpr bool operator==(const Board& a, const Board& b) {
    for (int i = 0; i < kCells; ++i)
        if (a.gem[i] != b.gem[i]) return false;
    return true;
}

// Every cell that is part of a horizontal or vertical run of three or more.
constexpr Mask find_matches(const Board& b) {
    Mask found = 0;
    for (int dir = 0; dir < 2; ++dir) {
        const int step = dir == 0 ? 1 : kSize;
        for (int line = 0; line < kSize; ++line) {
            const int start = dir == 0 ? cell(line, 0) : cell(0, line);
            int run = 1;
            for (int i = 1; i <= kSize; ++i) {
                const int here = start + i * step;  // only read when i < kSize
                const int prev = here - step;
                if (i < kSize && b.gem[here] != 0 && b.gem[here] == b.gem[prev]) {
                    ++run;
                    continue;
                }
                if (run >= 3)
                    for (int k = 0; k < run; ++k) found |= bit(prev - k * step);
                run = 1;
            }
        }
    }
    return found;
}

// Is this one cell in a run? Much cheaper than find_matches when only two cells changed.
constexpr bool in_run(const Board& b, int c) {
    const int row = c / kSize, col = c % kSize;
    const std::uint8_t g = b.gem[c];
    if (g == 0) return false;
    int across = 1, down = 1;
    for (int x = col - 1; x >= 0 && b.gem[cell(row, x)] == g; --x) ++across;
    for (int x = col + 1; x < kSize && b.gem[cell(row, x)] == g; ++x) ++across;
    for (int y = row - 1; y >= 0 && b.gem[cell(y, col)] == g; --y) ++down;
    for (int y = row + 1; y < kSize && b.gem[cell(y, col)] == g; ++y) ++down;
    return across >= 3 || down >= 3;
}

struct Move {
    int from = -1, to = -1;
    constexpr bool valid() const { return from >= 0; }
};

// Would swapping these two neighbours make a match? Takes a copy, so nothing to undo.
constexpr bool makes_match(Board b, int from, int to) {
    b.swap(from, to);
    return in_run(b, from) || in_run(b, to);
}

// The first swap, in reading order, that makes a match.
constexpr Move find_move(const Board& b) {
    for (int c = 0; c < kCells; ++c) {
        if (c % kSize + 1 < kSize && makes_match(b, c, c + 1)) return {c, c + 1};
        if (c + kSize < kCells && makes_match(b, c, c + kSize)) return {c, c + kSize};
    }
    return {};
}

// Clears the marked cells, lets the gems above fall and drops new ones in from the top.
constexpr void collapse(Board& b, Mask cleared, Rng& rng) {
    for (int col = 0; col < kSize; ++col) {
        int write = kSize - 1;
        for (int row = kSize - 1; row >= 0; --row) {
            const int c = cell(row, col);
            if ((cleared & bit(c)) == 0) b.gem[cell(write--, col)] = b.gem[c];
        }
        for (; write >= 0; --write)
            b.gem[cell(write, col)] = static_cast<std::uint8_t>(1 + rng.below(kGems));
    }
}

// A board with no run on it and at least one move. Each cell rules out at most two gems
// (the pair to its left, the pair above), so there is always something left to place.
constexpr Board fresh_board(Rng& rng) {
    while (true) {
        Board b;
        for (int c = 0; c < kCells; ++c) {
            const int row = c / kSize, col = c % kSize;
            std::uint8_t g = 0;
            do {
                g = static_cast<std::uint8_t>(1 + rng.below(kGems));
            } while ((col >= 2 && b.gem[c - 1] == g && b.gem[c - 2] == g) ||
                     (row >= 2 && b.gem[c - kSize] == g && b.gem[c - 2 * kSize] == g));
            b.gem[c] = g;
        }
        if (find_move(b).valid()) return b;
    }
}

constexpr void shuffle(Board& b, Rng& rng) {  // Fisher-Yates: every order equally likely
    for (int i = kCells - 1; i > 0; --i) b.swap(i, rng.below(i + 1));
}

// Rearranges the same gems until the board is playable. Some mixtures can't
// be made playable, so after a while it deals a new board instead of looping forever: in
// the compiler "forever" is a build error.
constexpr Board reshuffle(Board b, Rng& rng) {
    for (int attempt = 0; attempt < 50; ++attempt) {
        shuffle(b, rng);
        if (find_matches(b) == 0 && find_move(b).valid()) return b;
    }
    return fresh_board(rng);
}

// ---- game -------------------------------------------------------------------------------
struct State {
    int level = 1;
    std::uint32_t score = 0;
    int moves = kMovesPerLevel;
    Rng rng;
    int cursor = 0;
    bool selected = false;
    Board board;
};

constexpr bool operator==(const State& a, const State& b) {
    return a.level == b.level && a.score == b.score && a.moves == b.moves &&
           a.rng.state == b.rng.state && a.cursor == b.cursor && a.selected == b.selected &&
           a.board == b.board;
}

// Total score needed to finish a level. Each level asks for 50 more points than the last.
constexpr std::uint32_t goal(int level) {
    const std::uint32_t n = static_cast<std::uint32_t>(level);
    return 900 * n + 25 * n * (n - 1);
}

constexpr bool is_over(const State& s) { return s.moves == 0; }

// What a turn looked like on the way, for the animation. The cap limits what is shown,
// never how long a cascade may run.
struct Step {
    Board board;
    Mask marked = 0;
    std::uint32_t score = 0;
    int chain = 0;
};

constexpr int kMaxSteps = 24;

struct Turn {
    State state;
    Step steps[kMaxSteps] = {};
    int step_count = 0;
    int chain = 0;             // waves of matches this turn
    std::uint32_t gained = 0;  // points this turn
    bool started = false, bad_swap = false, level_up = false, shuffled = false;
    Move hint;

    constexpr void record(Mask marked) {
        if (step_count < kMaxSteps) steps[step_count++] = {state.board, marked, state.score, chain};
    }
};

constexpr int count_bits(Mask m) {
    int n = 0;
    for (; m != 0; m &= m - 1) ++n;
    return n;
}

constexpr Turn start_game(std::uint32_t seed) {
    Turn t;
    t.started = true;
    t.state.rng.state = seed;
    t.state.board = fresh_board(t.state.rng);
    t.state.cursor = cell(kSize / 2, kSize / 2);
    return t;
}

constexpr void play_swap(Turn& t, int to) {
    State& s = t.state;
    s.selected = false;
    if (!makes_match(s.board, s.cursor, to)) {
        t.bad_swap = true;  // costs nothing
        return;
    }
    s.board.swap(s.cursor, to);
    s.cursor = to;
    --s.moves;

    for (Mask m = find_matches(s.board); m != 0; m = find_matches(s.board)) {
        ++t.chain;
        const std::uint32_t points = static_cast<std::uint32_t>(10 * count_bits(m) * t.chain);
        t.gained += points;
        s.score = points > kMaxScore - s.score ? kMaxScore : s.score + points;
        t.record(m);
        collapse(s.board, m, s.rng);
        t.record(0);
    }

    if (s.score >= goal(s.level)) {
        t.level_up = true;
        while (s.level < kMaxLevel && s.score >= goal(s.level)) ++s.level;
        s.moves = kMovesPerLevel;
        s.board = fresh_board(s.rng);
    } else if (s.moves > 0 && !find_move(s.board).valid()) {
        t.shuffled = true;
        s.board = reshuffle(s.board, s.rng);
    }
}

// One key press. This is the whole game: old state + key -> new state.
constexpr Turn step(const State& before, int key) {
    if (key == 'n') return start_game(Rng{before.rng}.next());
    Turn t;
    t.state = before;
    State& s = t.state;
    if (is_over(s)) return t;

    const int row = s.cursor / kSize, col = s.cursor % kSize;
    int to = -1;
    switch (key) {
        case 'w': if (row > 0) to = s.cursor - kSize; break;
        case 's': if (row + 1 < kSize) to = s.cursor + kSize; break;
        case 'a': if (col > 0) to = s.cursor - 1; break;
        case 'd': if (col + 1 < kSize) to = s.cursor + 1; break;
        case ' ': s.selected = !s.selected; break;
        case '?': t.hint = find_move(s.board); break;
        default: break;
    }
    if (to < 0) return t;
    if (s.selected) play_swap(t, to);
    else s.cursor = to;
    return t;
}

}  // namespace crush
