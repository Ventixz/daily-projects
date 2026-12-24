// The same game as an ordinary program: driver SEED KEYS prints what `play --plain --keys`
// prints, followed by the save file. The tests compare the two.
// driver --balance plays whole games with two simple bots and reports how far they get.
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <initializer_list>

#include "../src/text.hpp"
using namespace crush;

struct Stdout {
    void put(char c) { std::putchar(c == '\f' ? '\n' : c); }
};

static State play_move(State s, Move m) {
    s.cursor = m.from;
    s.selected = true;
    return step(s, m.to == m.from + 1 ? 'd' : 's').state;
}

static int bot(std::uint32_t seed, bool greedy) {
    State s = start_game(seed).state;
    Rng dice{~seed};
    while (!is_over(s) && s.level < kMaxLevel) {
        Move best;
        int score = -1, seen = 0;
        for (int c = 0; c < kCells; ++c)
            for (int to : {c + 1, c + kSize}) {
                if (to >= kCells || (to == c + 1 && c % kSize == kSize - 1)) continue;
                if (!makes_match(s.board, c, to)) continue;
                Board b = s.board;
                b.swap(c, to);
                const int size = count_bits(find_matches(b));
                if (greedy ? size > score : dice.below(++seen) == 0) best = {c, to}, score = size;
            }
        s = play_move(s, best);
    }
    return s.level;
}

int main(int argc, char** argv) {
    if (argc == 2 && std::strcmp(argv[1], "--balance") == 0) {
        for (bool greedy : {false, true}) {
            int reached[kMaxLevel + 1] = {}, games = 2000;
            for (int i = 0; i < games; ++i) ++reached[bot(static_cast<std::uint32_t>(i), greedy)];
            std::printf("%s bot, share of %d games that finish level:", greedy ? "greedy" : "random", games);
            int left = games;
            for (int level = 1; level <= 10; ++level)
                std::printf(" %d:%.0f%%", level, 100.0 * (left -= reached[level]) / games);
            std::printf("\n");
        }
        return 0;
    }
    if (argc != 3) return std::fprintf(stderr, "usage: driver SEED KEYS | driver --balance\n"), 2;
    Stdout out;
    Turn t = start_game(static_cast<std::uint32_t>(std::strtoul(argv[1], nullptr, 10)));
    write_frames(out, t, 1, 0, false);
    for (const char* k = argv[2]; *k != 0; ++k) {
        const State before = t.state;
        t = step(before, *k);
        write_frames(out, t, before.level, before.moves - 1, false);
    }
    write_state(out, t.state);
}
