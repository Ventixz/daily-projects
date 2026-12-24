// Turning a game into text (a save file, the frames to show) and a save file back into a game.
#pragma once
#include "engine.hpp"

namespace crush {

// ---- output -----------------------------------------------------------------------------
// A C++17 constant expression can't allocate, and an array's size must be known before it
// is filled. So every writer runs twice: once into a Counter to learn the length, then into
// a Text of exactly that size.
struct Counter {
    int size = 0;
    constexpr void put(char) { ++size; }
};

// Not constexpr on purpose. Reaching it while compiling is an error that names it.
[[noreturn]] inline void text_buffer_overflow() { __builtin_trap(); }

template <int N>
struct Text {
    char data[N] = {};
    int size = 0;
    constexpr void put(char c) {
        if (size >= N) text_buffer_overflow();
        data[size++] = c;
    }
};

template <class Out>
constexpr void put(Out& out, const char* s) {
    for (; *s != 0; ++s) out.put(*s);
}

template <class Out>
constexpr void put_number(Out& out, std::uint32_t n) {
    std::uint32_t unit = 1;
    while (n / unit >= 10) unit *= 10;
    for (; unit != 0; unit /= 10) out.put(static_cast<char>('0' + n / unit % 10));
}

// ---- save files -------------------------------------------------------------------------
template <class Out>
constexpr void write_state(Out& out, const State& s) {
    put(out, "crush 1\nlevel ");
    put_number(out, static_cast<std::uint32_t>(s.level));
    put(out, "\nscore ");
    put_number(out, s.score);
    put(out, "\nmoves ");
    put_number(out, static_cast<std::uint32_t>(s.moves));
    put(out, "\nseed ");
    put_number(out, s.rng.state);
    put(out, "\ncursor ");
    put_number(out, static_cast<std::uint32_t>(s.cursor));
    put(out, "\nselected ");
    put_number(out, s.selected ? 1 : 0);
    put(out, "\nboard\n");
    for (int c = 0; c < kCells; ++c) {
        out.put(static_cast<char>('A' + s.board.gem[c] - 1));
        if (c % kSize == kSize - 1) out.put('\n');
    }
}

enum class Error { none, syntax, number, range, gem, trailing, has_match, no_moves, goal_met };

struct Parsed {
    Error error = Error::none;
    State state;
};

struct Reader {
    const char* text;
    int size;
    int pos = 0;
    Error error = Error::none;

    constexpr void fail(Error e) {
        if (error == Error::none) error = e;
    }

    constexpr void expect(const char* s) {
        for (; *s != 0 && error == Error::none; ++s) {
            if (pos < size && text[pos] == *s) ++pos;
            else fail(Error::syntax);
        }
    }

    // Decimal, no sign, no leading zero, so each state has exactly one spelling.
    constexpr std::uint32_t number(std::uint32_t low, std::uint32_t high) {
        if (error != Error::none) return low;
        const int start = pos;
        std::uint64_t n = 0;
        while (pos < size && text[pos] >= '0' && text[pos] <= '9') {
            n = n * 10 + static_cast<std::uint64_t>(text[pos++] - '0');
            if (n > 0xFFFFFFFFu) {
                fail(Error::range);
                return low;
            }
        }
        if (pos == start || (text[start] == '0' && pos - start > 1)) {
            fail(Error::number);
            return low;
        }
        if (n < low || n > high) {
            fail(Error::range);
            return low;
        }
        return static_cast<std::uint32_t>(n);
    }
};

constexpr Parsed parse_state(const char* text, int size) {
    Reader in{text, size};
    State s;
    in.expect("crush 1\nlevel ");
    s.level = static_cast<int>(in.number(1, kMaxLevel));
    in.expect("\nscore ");
    s.score = in.number(0, kMaxScore);
    in.expect("\nmoves ");
    s.moves = static_cast<int>(in.number(0, kMovesPerLevel));
    in.expect("\nseed ");
    s.rng.state = in.number(0, 0xFFFFFFFFu);
    in.expect("\ncursor ");
    s.cursor = static_cast<int>(in.number(0, kCells - 1));
    in.expect("\nselected ");
    s.selected = in.number(0, 1) == 1;
    in.expect("\nboard\n");
    for (int c = 0; c < kCells && in.error == Error::none; ++c) {
        const char g = in.pos < in.size ? in.text[in.pos++] : '\0';
        if (g < 'A' || g >= 'A' + kGems) in.fail(Error::gem);
        else s.board.gem[c] = static_cast<std::uint8_t>(g - 'A' + 1);
        if (c % kSize == kSize - 1) in.expect("\n");
    }
    if (in.error == Error::none && in.pos != in.size) in.fail(Error::trailing);

    // Well-formed, but could the game have got here? step() relies on these.
    if (in.error == Error::none) {
        if (find_matches(s.board) != 0) in.fail(Error::has_match);
        else if (!is_over(s) && !find_move(s.board).valid()) in.fail(Error::no_moves);
        else if (s.level < kMaxLevel && s.score >= goal(s.level)) in.fail(Error::goal_met);
    }
    if (in.error != Error::none) return {in.error, State{}};
    return {Error::none, s};
}

// ---- frames -----------------------------------------------------------------------------
struct View {
    const Board& board;
    Mask marked = 0;  // drawn as an explosion
    Mask cursor = 0;  // [A]
    Mask picked = 0;  // <A>
};

template <class Out>
constexpr void end_line(Out& out, bool color) {
    put(out, color ? "\x1b[K\n" : "\n");  // erase what a longer, older line left behind
}

template <class Out>
constexpr void write_board(Out& out, const View& v, bool color) {
    // Background per gem. The letter carries the same information without the colour.
    const char* const paint[kGems + 1] = {"",      "48;5;203", "48;5;215", "48;5;227",
                                          "48;5;114", "48;5;117", "48;5;183"};
    for (int row = 0; row < kSize; ++row) {
        put(out, "  ");
        for (int col = 0; col < kSize; ++col) {
            const int c = cell(row, col);
            const int g = v.board.gem[c];
            const bool boom = (v.marked & bit(c)) != 0;
            const bool cur = (v.cursor & bit(c)) != 0, pick = (v.picked & bit(c)) != 0;
            if (color) {
                put(out, "\x1b[1;38;5;16;");
                put(out, boom ? "48;5;231" : paint[g]);
                out.put('m');
            }
            out.put(pick ? '<' : cur ? '[' : ' ');
            out.put(boom ? '*' : static_cast<char>('A' + g - 1));
            out.put(pick ? '>' : cur ? ']' : ' ');
            if (color) put(out, "\x1b[0m");
        }
        end_line(out, color);
    }
}

template <class Out>
constexpr void write_header(Out& out, int level, std::uint32_t score, int moves, bool color) {
    put(out, "  META CRUSH SAGA   level ");
    put_number(out, static_cast<std::uint32_t>(level));
    end_line(out, color);
    put(out, "  score ");
    put_number(out, score);
    put(out, " / ");
    put_number(out, goal(level));
    put(out, "   moves ");
    put_number(out, static_cast<std::uint32_t>(moves));
    end_line(out, color);
    end_line(out, color);
}

template <class Out>
constexpr void write_message(Out& out, const Turn& t) {
    if (t.gained > 0) {
        out.put('+');
        put_number(out, t.gained);
        if (t.chain > 1) {
            put(out, ", chain x");
            put_number(out, static_cast<std::uint32_t>(t.chain));
        }
        put(out, ". ");
    }
    if (t.level_up) put(out, "Next level!");
    else if (is_over(t.state)) put(out, "Out of moves. Press n for a new game.");
    else if (t.shuffled) put(out, "No moves left on the board: shuffled.");
    else if (t.bad_swap) put(out, "That swap makes no match.");
    else if (t.hint.valid()) put(out, "Try swapping the two marked gems.");
    else if (t.state.selected) put(out, "Pick a direction to swap.");
    else if (t.started) put(out, "Line up three. Good luck!");
}

// Every frame of the turn, each ended by a form feed. The last one is where it stops.
template <class Out>
constexpr void write_frames(Out& out, const Turn& t, int level_before, int moves_during, bool color) {
    for (int i = 0; i < t.step_count; ++i) {
        const Step& st = t.steps[i];
        write_header(out, level_before, st.score, moves_during, color);
        write_board(out, View{st.board, st.marked, 0, 0}, color);
        end_line(out, color);
        if (st.chain > 1) {
            put(out, "  chain x");
            put_number(out, static_cast<std::uint32_t>(st.chain));
        }
        end_line(out, color);
        end_line(out, color);
        out.put('\f');
    }
    const State& s = t.state;
    Mask picked = s.selected ? bit(s.cursor) : 0;
    if (t.hint.valid()) picked |= bit(t.hint.from) | bit(t.hint.to);
    write_header(out, s.level, s.score, s.moves, color);
    write_board(out, View{s.board, 0, bit(s.cursor), picked}, color);
    end_line(out, color);
    put(out, "  ");
    write_message(out, t);
    end_line(out, color);
    put(out, "  wasd/arrows move   space pick   ? hint   n new   q quit");
    end_line(out, color);
    out.put('\f');
}

}  // namespace crush
