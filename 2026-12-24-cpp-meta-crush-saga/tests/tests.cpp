// Two kinds of test share this file. The static_asserts have already passed if it compiles.
// The rest run the same constexpr functions as ordinary code, on far more input than a
// compiler would put up with, against slow versions written to be obviously right.
#include <algorithm>
#include <cstdio>
#include <cstring>
#include <random>
#include <string>
#include <vector>

#include "../src/text.hpp"
using namespace crush;

static long checks = 0, failures = 0;
#define CHECK(x) \
    (++checks, (x) ? void() : (++failures, void(std::printf("%s:%d: failed: %s\n", __FILE__, __LINE__, #x))))

// ---- at compile time --------------------------------------------------------------------
constexpr Board board_of(const char* rows) {  // 64 letters; spaces are skipped, '.' is empty
    Board b;
    int c = 0;
    for (; *rows != 0; ++rows)
        if (*rows != ' ') b.gem[c++] = static_cast<std::uint8_t>(*rows == '.' ? 0 : *rows - 'A' + 1);
    if (c != kCells) text_buffer_overflow();
    return b;
}

// Diagonal stripes: no run and no move.
#define STUCK "ABCDEFAB CDEFABCD EFABCDEF ABCDEFAB CDEFABCD EFABCDEF ABCDEFAB CDEFABCD"
static_assert(find_matches(board_of(STUCK)) == 0);
static_assert(!find_move(board_of(STUCK)).valid());

// An L of five: each arm is a run, and the corner counts once.
constexpr Board kElbow = board_of("ABCDEFAB ABDEFABC AAAEFBCD CDBFABCE DEFABCDF EFABCDEA FABCDEFB BCDEFABC");
static_assert(find_matches(kElbow) == (bit(0) | bit(8) | bit(16) | bit(17) | bit(18)));
static_assert(count_bits(find_matches(kElbow)) == 5);

// The end of one row and the start of the next are neighbours in memory, not on the board.
static_assert(find_matches(board_of("BCDEFCAA ABCDEFBC CDEFABDE EFABCDFA ABCDEFAB CDEFABCD EFABCDEF BCDEFABC")) == 0);
// Runs against the right and bottom edges, and a full line of eight.
static_assert(find_matches(board_of("BCDEFAAA CDEFABCD EFABCDEF ABCDEFAB CDEFABCD EFABCDEF ABCDEFAF CDEFABCF")) ==
              (bit(5) | bit(6) | bit(7) | bit(47) | bit(55) | bit(63)));
static_assert(find_matches(board_of("BBBBBBBB CDEFABCD EFABCDEF ABCDEFAB CDEFABCD EFABCDEF ABCDEFAB CDEFABCD")) == 0xFF);
static_assert(find_matches(Board{}) == 0);  // empty cells don't match each other

static_assert(Rng{0}.next() != 0 && Rng{0}.next() == Rng{0}.next());
static_assert(goal(1) == 900 && goal(2) == 1850 && goal(kMaxLevel) < kMaxScore);

template <int N>
constexpr Text<N> save(const State& s) {
    Text<N> out;
    write_state(out, s);
    return out;
}
constexpr State kStart = start_game(2026).state;
constexpr auto kSaved = save<200>(kStart);
static_assert(parse_state(kSaved.data, kSaved.size).error == Error::none);
static_assert(parse_state(kSaved.data, kSaved.size).state == kStart);

// A whole turn, cascade included, in the compiler.
constexpr Turn first_match(State s) {
    const Move m = find_move(s.board);
    s.cursor = m.from;
    s.selected = true;
    return step(s, m.to == m.from + 1 ? 'd' : 's');
}
constexpr Turn kPlayed = first_match(kStart);
static_assert(kPlayed.chain >= 1 && kPlayed.gained >= 30 && kPlayed.state.moves == kMovesPerLevel - 1);
static_assert(find_matches(kPlayed.state.board) == 0);

struct Gen {  // mt19937 returns an unsigned long here; the tests want 32 bits
    std::mt19937 engine{12345};
    std::uint32_t operator()() { return static_cast<std::uint32_t>(engine()); }
};

// ---- slow versions ----------------------------------------------------------------------
static Mask slow_matches(const Board& b) {
    Mask m = 0;
    for (int r = 0; r < kSize; ++r)
        for (int c = 0; c < kSize; ++c) {
            auto same = [&](int dr, int dc) {
                if (r + 2 * dr >= kSize || c + 2 * dc >= kSize) return;
                const int x = cell(r, c), y = cell(r + dr, c + dc), z = cell(r + 2 * dr, c + 2 * dc);
                if (b.gem[x] && b.gem[x] == b.gem[y] && b.gem[y] == b.gem[z]) m |= bit(x) | bit(y) | bit(z);
            };
            same(0, 1);
            same(1, 0);
        }
    return m;
}

static bool slow_makes_match(Board b, int from, int to) {
    std::swap(b.gem[from], b.gem[to]);
    return slow_matches(b) != 0;
}

static Move slow_move(const Board& b) {
    for (int c = 0; c < kCells; ++c) {
        if (c % kSize != kSize - 1 && slow_makes_match(b, c, c + 1)) return {c, c + 1};
        if (c < kCells - kSize && slow_makes_match(b, c, c + kSize)) return {c, c + kSize};
    }
    return {};
}

static std::string saved(const State& s) {
    const auto t = save<200>(s);
    return std::string(t.data, static_cast<std::size_t>(t.size));
}
static Parsed parsed(const std::string& s) { return parse_state(s.data(), static_cast<int>(s.size())); }

// ---- at run time ------------------------------------------------------------------------
static void test_matches(Gen& gen) {
    for (int i = 0; i < 200000; ++i) {
        Board b;
        const unsigned gems = 2 + gen() % 5;  // fewer gems, more overlapping runs
        for (auto& g : b.gem) g = static_cast<std::uint8_t>(gen() % 20 == 0 ? 0 : 1 + gen() % gems);
        const Mask m = find_matches(b);
        CHECK(m == slow_matches(b));
        for (int c = 0; c < kCells; ++c) CHECK(in_run(b, c) == ((m & bit(c)) != 0));
    }
}

static void test_collapse(Gen& gen) {
    for (int i = 0; i < 20000; ++i) {
        Board b;
        for (auto& g : b.gem) g = static_cast<std::uint8_t>(1 + gen() % kGems);
        const Mask cleared = (Mask{gen()} << 32 | gen()) & (Mask{gen()} << 32 | gen());
        Board after = b;
        Rng rng{static_cast<std::uint32_t>(gen())};
        collapse(after, cleared, rng);
        bool ok = true;
        for (int col = 0; col < kSize; ++col) {
            std::vector<int> kept, now;
            for (int row = 0; row < kSize; ++row) {
                if (!(cleared & bit(cell(row, col)))) kept.push_back(b.gem[cell(row, col)]);
                now.push_back(after.gem[cell(row, col)]);
            }
            ok = ok && std::equal(kept.rbegin(), kept.rend(), now.rbegin());
            for (int g : now) ok = ok && g >= 1 && g <= kGems;
        }
        CHECK(ok);
    }
}

static void test_random() {
    // Chi-squared over 6 gems (5 degrees of freedom): 20.5 is the 0.1% point.
    for (std::uint32_t seed : {0u, 1u, 0xFFFFFFFFu, 2026u}) {
        Rng rng{seed};
        int seen[kGems] = {};
        for (int i = 0; i < 600000; ++i) ++seen[rng.below(kGems)];
        double chi = 0;
        for (int n : seen) chi += (n - 100000.0) * (n - 100000.0) / 100000.0;
        CHECK(chi < 20.5);
    }
    // With n = 3 * 2^30, plain `% n` would return the lowest third twice as often.
    Rng rng{5};
    int low = 0;
    for (int i = 0; i < 100000; ++i) low += rng.below(0x60000000) < 0x20000000;
    CHECK(low > 32500 && low < 34200);
}

static void test_boards() {
    // Number the cells, shuffle, and see where each number lands: 63 * 63 = 3969 degrees of
    // freedom, standard deviation 89, so 4400 is far outside what chance does.
    static int landed[kCells][kCells];
    Rng mixer{9};
    const int rounds = 64000;
    for (int i = 0; i < rounds; ++i) {
        Board b;
        for (int c = 0; c < kCells; ++c) b.gem[c] = static_cast<std::uint8_t>(c);
        shuffle(b, mixer);
        for (int c = 0; c < kCells; ++c) ++landed[c][b.gem[c]];
    }
    double chi = 0;
    for (auto& row : landed)
        for (int n : row) chi += (n - 1000.0) * (n - 1000.0) / 1000.0;
    CHECK(chi > 3500 && chi < 4400);

    for (std::uint32_t seed = 0; seed < 20000; ++seed) {
        Rng rng{seed};
        const Board b = fresh_board(rng);
        CHECK(slow_matches(b) == 0 && slow_move(b).valid());
    }
    for (std::uint32_t seed = 0; seed < 500; ++seed) {
        Rng rng{seed};
        const Board from = board_of(STUCK), to = reshuffle(from, rng);
        CHECK(slow_matches(to) == 0 && slow_move(to).valid());
        CHECK(std::is_permutation(from.gem, from.gem + kCells, to.gem));  // the same gems
    }
    Board hopeless;  // one kind of gem: no arrangement is free of runs
    for (auto& g : hopeless.gem) g = 1;
    Rng rng{1};
    const Board dealt = reshuffle(hopeless, rng);
    CHECK(slow_matches(dealt) == 0 && slow_move(dealt).valid());
}

// Random keys, checking every turn against the rules as LEARNING.md states them.
static void test_games(Gen& gen) {
    long ups = 0, overs = 0, chains = 0, bad = 0;
    const char keys[] = "wasdwasd    ?x";
    for (int game = 0; game < 1500; ++game) {
        State s = start_game(gen()).state;
        for (int i = 0; i < 400; ++i) {
            if (gen() % 4 == 0 && !is_over(s)) {  // steer onto a real move now and then
                const Move m = slow_move(s.board);
                s.cursor = m.from;
                s.selected = true;
                const Turn t = step(s, m.to == m.from + 1 ? 'd' : 's');
                CHECK(t.chain >= 1 && t.gained >= 30 && t.state.cursor == m.to && !t.state.selected);
                CHECK(t.level_up || t.state.moves == s.moves - 1);
                // Replay the points from the recorded steps: 10 per gem, times the wave.
                std::uint32_t points = 0;
                int recorded = 0;
                for (int k = 0; k < t.step_count; ++k) {
                    const Step& st = t.steps[k];
                    CHECK(st.score ==
                          s.score + points + (st.marked ? static_cast<std::uint32_t>(10 * count_bits(st.marked) * st.chain) : 0u));
                    if (!st.marked) continue;
                    CHECK(st.marked == slow_matches(st.board) && st.chain == ++recorded);
                    points += static_cast<std::uint32_t>(10 * count_bits(st.marked) * st.chain);
                }
                if (t.chain * 2 <= kMaxSteps) CHECK(points == t.gained && recorded == t.chain);
                CHECK(t.state.score == s.score + t.gained);
                CHECK(t.level_up == (t.state.score >= goal(s.level)));
                if (t.level_up) CHECK(t.state.level > s.level && t.state.moves == kMovesPerLevel);
                chains += t.chain > 1;
                ups += t.level_up;
                s = t.state;
            } else {
                const char key = keys[gen() % (sizeof keys - 1)];
                const Turn t = step(s, key);
                if (is_over(s)) CHECK(t.state == s);
                if (t.bad_swap) {
                    State same = s;
                    same.selected = false;
                    CHECK(t.state == same);
                    ++bad;
                }
                if (key == '?' && !is_over(s)) CHECK(t.hint.from == slow_move(s.board).from && t.hint.to == slow_move(s.board).to);
                s = t.state;
            }
            CHECK(slow_matches(s.board) == 0);
            CHECK(is_over(s) || slow_move(s.board).valid());
            const Parsed p = parsed(saved(s));
            CHECK(p.error == Error::none && p.state == s);
            if (is_over(s)) {
                ++overs;
                CHECK(s.score < goal(s.level));
                for (int c = 0; c < kCells; ++c) {
                    State ended = s;
                    ended.cursor = c;
                    for (const char* k = "wasd ?"; *k; ++k) {
                        CHECK(step(ended, *k).state == ended);
                        ended.selected = true;
                        CHECK(step(ended, *k).state == ended);
                        ended.selected = false;
                    }
                }
                const State again = step(s, 'n').state;
                CHECK(again.level == 1 && again.score == 0 && again.moves == kMovesPerLevel && !(again.board == s.board));
                break;
            }
        }
    }
    CHECK(ups > 100 && overs > 100 && chains > 1000 && bad > 1000);  // the test saw everything
}

static void test_edges() {
    State s = start_game(3).state;
    for (bool selected : {false, true})
        for (int c = 0; c < kCells; ++c) {
            s.cursor = c;
            s.selected = selected;
            if (c < kSize) CHECK(step(s, 'w').state == s);
            if (c >= kCells - kSize) CHECK(step(s, 's').state == s);
            if (c % kSize == 0) CHECK(step(s, 'a').state == s);
            if (c % kSize == kSize - 1) CHECK(step(s, 'd').state == s);
        }
    // The score sticks at its maximum instead of wrapping.
    s.level = kMaxLevel;
    s.score = kMaxScore - 5;
    CHECK(first_match(s).state.score == kMaxScore);
    CHECK(first_match(s).state.level == kMaxLevel);
    // A cascade longer than the animation has room for keeps only the first steps.
    Turn t;
    for (int i = 0; i < kMaxSteps + 3; ++i) {
        t.chain = i;
        t.record(0);
    }
    CHECK(t.step_count == kMaxSteps && t.steps[kMaxSteps - 1].chain == kMaxSteps - 1);
    // One turn may finish more than one level.
    s = start_game(3).state;
    s.score = goal(3) - 1;
    CHECK(first_match(s).state.level >= 4);
}

// After a swap that leaves no moves, the board is shuffled. That is rare, so search for it.
static void test_shuffle() {
    int seen = 0;
    for (std::uint32_t seed = 0; seed < 3000 && seen < 5; ++seed) {
        State s = start_game(seed).state;
        while (!is_over(s) && seen < 5) {
            const Turn t = first_match(s);
            if (t.shuffled) {
                ++seen;
                CHECK(!slow_move(t.steps[t.step_count - 1].board).valid());
                CHECK(slow_move(t.state.board).valid() && t.state.moves > 0);
            }
            s = t.state;
        }
    }
    CHECK(seen == 5);
}

static void test_parser(Gen& gen) {
    const std::string good = saved(start_game(1).state);
    auto with = [&](const char* from, const char* to) {
        std::string s = good;
        const auto at = s.find(from);
        CHECK(at != std::string::npos);
        return parsed(s.replace(at, std::strlen(from), to)).error;
    };
    CHECK(with("level 1", "level 0") == Error::range);
    CHECK(with("level 1", "level 100") == Error::range);
    CHECK(with("level 1", "level 01") == Error::number);
    CHECK(with("level 1", "level -1") == Error::number);
    CHECK(with("level 1", "level ") == Error::number);
    CHECK(with("score 0", "score 900") == Error::goal_met);
    CHECK(with("score 0", "score 899") == Error::none);
    CHECK(with("score 0", "score 4294967296") == Error::range);
    CHECK(with("score 0", "score 99999999999999999999999999") == Error::range);
    CHECK(with("score 0", "score 18446744073709551621") == Error::range);  // 2^64 + 5
    CHECK(with("moves 20", "moves 21") == Error::range);
    CHECK(with("cursor 36", "cursor 64") == Error::range);
    CHECK(with("selected 0", "selected 2") == Error::range);
    CHECK(with("crush 1", "crush 2") == Error::syntax);
    CHECK(with("board\n", "board\nG") == Error::gem);
    CHECK(parsed(good + "\n").error == Error::trailing);
    CHECK(parsed("").error == Error::syntax);
    const auto board_at = good.find("board\n") + 6;
    CHECK(parsed(good.substr(0, board_at) + "AAABCDEF" + good.substr(board_at + 8)).error == Error::has_match);
    std::string stuck = good.substr(0, board_at);
    for (const char* c = STUCK " "; *c; ++c) stuck += *c == ' ' ? '\n' : *c;
    CHECK(parsed(stuck).error == Error::no_moves);
    stuck.replace(stuck.find("moves 20"), 8, "moves 0");
    CHECK(parsed(stuck).error == Error::none);  // fine once the game is over
    for (std::size_t n = 0; n < good.size(); ++n) CHECK(parsed(good.substr(0, n)).error != Error::none);

    // Whatever is accepted must be exactly what would be written back.
    const std::string alphabet = good + "0123456789-+ \n\r\tGZz";
    int accepted = 0;
    for (int i = 0; i < 300000; ++i) {
        std::string s = good;
        for (unsigned k = 1 + gen() % 3; k != 0 && !s.empty(); --k) {
            const std::size_t at = gen() % s.size();
            const char c = alphabet[gen() % alphabet.size()];
            switch (gen() % 3) {
                case 0: s[at] = c; break;
                case 1: s.insert(at, 1, c); break;
                default: s.erase(at, 1);
            }
        }
        const Parsed p = parsed(s);
        if (p.error != Error::none) continue;
        ++accepted;
        CHECK(saved(p.state) == s);
    }
    CHECK(accepted > 1000);
}

int main() {
    Gen gen;
    test_matches(gen);
    test_collapse(gen);
    test_random();
    test_boards();
    test_games(gen);
    test_edges();
    test_shuffle();
    test_parser(gen);
    std::printf("%ld checks, %ld failed\n", checks, failures);
    return failures != 0;
}
