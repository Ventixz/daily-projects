// Tests: assembler bytes vs GNU as, W^X memory, expression JIT vs interpreter.
#include <sys/wait.h>
#include <unistd.h>

#include <climits>
#include <csignal>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <iostream>
#include <limits>
#include <random>
#include <sstream>
#include <string>
#include <vector>

#include "assembler.hpp"
#include "expr.hpp"
#include "memory_pages.hpp"

using namespace jit;
using I = std::int64_t;

static int g_checks = 0, g_failures = 0;

#define CHECK(cond)                                                                       \
    do {                                                                                  \
        ++g_checks;                                                                       \
        if (!(cond)) {                                                                    \
            ++g_failures;                                                                 \
            std::fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);          \
        }                                                                                 \
    } while (0)

#define CHECK_EQ(a, b)                                                                    \
    do {                                                                                  \
        ++g_checks;                                                                       \
        auto va_ = (a);                                                                   \
        auto vb_ = (b);                                                                   \
        if (!(va_ == vb_)) {                                                                \
            ++g_failures;                                                                 \
            std::cerr << "FAIL " << __FILE__ << ":" << __LINE__ << ": " #a " == " #b " (" \
                      << va_ << " vs " << vb_ << ")\n";                                    \
        }                                                                                 \
    } while (0)

template <typename E, typename F>
static bool throws(F&& f) {
    try {
        f();
    } catch (const E&) {
        return true;
    } catch (...) {
        return false;
    }
    return false;
}

// Run f in a child process; return the signal it died of (0 if it exited).
static int dies_with(const std::function<void()>& f) {
    std::fflush(nullptr);
    pid_t pid = fork();
    if (pid == 0) {
        // Sanitizers install their own SIGSEGV handler and turn the fault into
        // exit(1); restore the default so the child dies of the signal itself.
        std::signal(SIGSEGV, SIG_DFL);
        f();
        _exit(0);
    }
    int st = 0;
    waitpid(pid, &st, 0);
    return WIFSIGNALED(st) ? WTERMSIG(st) : 0;
}

// ------------------------------------------------------------ assembler vs GNU as

struct AsmCase {
    std::string text;                      // AT&T syntax for GNU as
    std::function<void(Assembler&)> emit;  // the same thing through our API
};

static const char* const kReg32[] = {"eax", "ecx", "edx",  "ebx",  "esp",  "ebp",  "esi",  "edi",
                                     "r8d", "r9d", "r10d", "r11d", "r12d", "r13d", "r14d", "r15d"};

static std::string tmpdir() {
    static const std::string dir = [] {
        const char* base = std::getenv("TMPDIR");
        std::string t = std::string(base && *base ? base : "/tmp") + "/jit-tests-XXXXXX";
        std::vector<char> buf(t.begin(), t.end());
        buf.push_back('\0');
        if (!mkdtemp(buf.data())) {
            std::perror("mkdtemp");
            std::exit(1);
        }
        return std::string(buf.data());
    }();
    return dir;
}

// Assemble with GNU as and return the .text bytes; empty + ok=false on error.
static std::vector<std::uint8_t> gnu_as(const std::string& text, bool& ok) {
    const std::string d = tmpdir();
    {
        std::ofstream f(d + "/t.s");
        f << ".text\n" << text << "\n";
    }
    const std::string cmd = "as --64 -o " + d + "/t.o " + d + "/t.s 2>" + d + "/t.err && objcopy -O binary -j .text " +
                            d + "/t.o " + d + "/t.bin";
    ok = std::system(cmd.c_str()) == 0;
    std::vector<std::uint8_t> out;
    if (!ok) return out;
    std::ifstream f(d + "/t.bin", std::ios::binary);
    out.assign(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>());
    return out;
}

static std::string hex(const std::vector<std::uint8_t>& v) {
    std::ostringstream o;
    for (auto b : v) {
        char buf[4];
        std::snprintf(buf, sizeof buf, "%02x ", b);
        o << buf;
    }
    return o.str();
}

static std::vector<AsmCase> asm_cases() {
    std::vector<AsmCase> cs;
    auto R = [](int i) { return static_cast<Reg>(i); };
    auto n = [](int i) { return std::string("%") + reg_name(static_cast<Reg>(i)); };

    struct RR {
        const char* mnem;
        void (Assembler::*fn)(Reg, Reg);
    };
    const RR rr[] = {{"mov", &Assembler::mov}, {"add", &Assembler::add}, {"sub", &Assembler::sub},
                     {"and", &Assembler::and_}, {"or", &Assembler::or_},  {"xor", &Assembler::xor_},
                     {"cmp", &Assembler::cmp}, {"test", &Assembler::test}, {"imul", &Assembler::imul}};
    for (const auto& op : rr)
        for (int d = 0; d < 16; ++d)
            for (int s = 0; s < 16; ++s)
                cs.push_back({std::string(op.mnem) + "q " + n(s) + ", " + n(d),
                              [=](Assembler& a) { (a.*op.fn)(R(d), R(s)); }});

    for (int r = 0; r < 16; ++r) {
        cs.push_back({"negq " + n(r), [=](Assembler& a) { a.neg(R(r)); }});
        cs.push_back({"idivq " + n(r), [=](Assembler& a) { a.idiv(R(r)); }});
        cs.push_back({"push " + n(r), [=](Assembler& a) { a.push(R(r)); }});
        cs.push_back({"pop " + n(r), [=](Assembler& a) { a.pop(R(r)); }});
        cs.push_back({"call *" + n(r), [=](Assembler& a) { a.call(R(r)); }});
        for (std::uint64_t v : {0ull, 1ull, 0x8000000000000000ull, 0x0123456789abcdefull, ~0ull})
            cs.push_back({"movabs $" + std::to_string(v) + ", " + n(r), [=](Assembler& a) { a.mov_imm64(R(r), v); }});
        for (std::int32_t v : {0, 1, -1, 127, -128, 128, INT32_MAX, INT32_MIN})
            cs.push_back({"movq $" + std::to_string(v) + ", " + n(r), [=](Assembler& a) { a.mov_imm32(R(r), v); }});
        for (std::int32_t v : {0, 1, -1, 127, -128, 128, -129, 100000, INT32_MIN}) {
            const std::string imm = "$" + std::to_string(v) + ", " + n(r);
            cs.push_back({"addq " + imm, [=](Assembler& a) { a.add_imm(R(r), v); }});
            cs.push_back({"subq " + imm, [=](Assembler& a) { a.sub_imm(R(r), v); }});
            cs.push_back({"cmpq " + imm, [=](Assembler& a) { a.cmp_imm(R(r), v); }});
        }
        for (int c = 0; c < 16; ++c)
            cs.push_back({std::string("set") + cond_name(static_cast<Cond>(c)) + " %" + reg8_name(R(r)),
                          [=](Assembler& a) { a.setcc(static_cast<Cond>(c), R(r)); }});
        for (int s = 0; s < 16; ++s)
            cs.push_back({std::string("movzbl %") + reg8_name(R(s)) + ", %" + kReg32[r],
                          [=](Assembler& a) { a.movzx_8(R(r), R(s)); }});
        for (int other = 0; other < 16; ++other)
            for (std::int32_t disp : {0, 8, -8, 127, -128, 128, -129, 100000, INT32_MIN}) {
                const std::string m = std::to_string(disp) + "(" + n(r) + ")";
                cs.push_back({"movq " + m + ", " + n(other), [=](Assembler& a) { a.load(R(other), Mem{R(r), disp}); }});
                cs.push_back({"movq " + n(other) + ", " + m, [=](Assembler& a) { a.store(Mem{R(r), disp}, R(other)); }});
            }
        cs.push_back({"lea 1f(%rip), " + n(r) + "\n.byte 0xaa, 0xbb\n1:", [=](Assembler& a) {
                          auto l = a.new_label();
                          a.lea_rip(R(r), l);
                          std::uint8_t b[] = {0xaa, 0xbb};
                          a.bytes(b, 2);
                          a.bind(l);
                      }});
    }
    cs.push_back({"cqo", [](Assembler& a) { a.cqo(); }});
    cs.push_back({"ret", [](Assembler& a) { a.ret(); }});
    cs.push_back({"syscall", [](Assembler& a) { a.syscall(); }});
    cs.push_back({"nop", [](Assembler& a) { a.nop(); }});
    // Far enough apart that GNU as can't use its 2-byte short jumps either.
    cs.push_back({"jmp 1f\n.fill 300, 1, 0x90\n1:", [](Assembler& a) {
                      auto l = a.new_label();
                      a.jmp(l);
                      for (int i = 0; i < 300; ++i) a.nop();
                      a.bind(l);
                  }});
    for (int c = 0; c < 16; ++c)
        cs.push_back({std::string("1:\n.fill 300, 1, 0x90\nj") + cond_name(static_cast<Cond>(c)) + " 1b",
                      [=](Assembler& a) {
                          auto l = a.new_label();
                          a.bind(l);
                          for (int i = 0; i < 300; ++i) a.nop();
                          a.jcc(static_cast<Cond>(c), l);
                      }});
    return cs;
}

static void test_assembler_matches_gnu_as() {
    bool ok = false;
    gnu_as("nop", ok);
    if (!ok) {
        std::fprintf(stderr, "SKIP assembler-vs-gas: GNU as/objcopy not available\n");
        return;
    }
    auto cs = asm_cases();
    // One big file first; only on a mismatch go case by case to find it.
    std::string all;
    Assembler mine;
    for (auto& c : cs) {
        all += c.text + "\n";
        c.emit(mine);
    }
    auto theirs = gnu_as(all, ok);
    auto ours = mine.finish();
    CHECK(ok);
    ++g_checks;
    if (ok && ours == theirs) {
        std::printf("  assembler: %zu instruction forms byte-identical to GNU as (%zu bytes)\n", cs.size(), ours.size());
        return;
    }
    ++g_failures;
    int shown = 0;
    for (auto& c : cs) {
        Assembler a;
        c.emit(a);
        auto x = a.finish();
        auto y = gnu_as(c.text, ok);
        if (!ok || x != y) {
            std::fprintf(stderr, "FAIL asm '%s': ours [%s] gas [%s]%s\n", c.text.c_str(), hex(x).c_str(),
                         hex(y).c_str(), ok ? "" : " (gas error)");
            if (++shown == 20) break;
        }
    }
}

static void test_assembler_labels() {
    Assembler a;
    auto l = a.new_label();
    a.jmp(l);
    CHECK(throws<std::logic_error>([&] { a.finish(); }));  // never bound
    a.bind(l);
    CHECK(throws<std::logic_error>([&] { a.bind(l); }));   // bound twice
    CHECK(throws<std::logic_error>([&] { a.jmp(Assembler::Label{99}); }));
    auto code = a.finish();
    CHECK_EQ(code.size(), 5u);
    CHECK_EQ(int(code[1]), 0);  // jump to the very next instruction: rel32 = 0
}

// ------------------------------------------------------------ MemoryPages

static void test_memory_pages() {
    const std::size_t ps = MemoryPages::page_size();
    MemoryPages p(1);
    CHECK_EQ(p.capacity(), ps);
    CHECK(!p.executable());
    CHECK(throws<std::logic_error>([&] { p.entry<void (*)()>(); }));
    std::vector<std::uint8_t> big(ps + 1, 0x90);
    CHECK(throws<std::length_error>([&] { p.push(big); }));
    CHECK_EQ(p.size(), 0u);  // a failed push writes nothing

    MemoryPages q(ps + 1);
    CHECK_EQ(q.capacity(), 2 * ps);

    // mov eax, 42 ; ret  (rax upper half zeroed by the 32-bit move)
    p.push({0xB8, 42, 0, 0, 0, 0xC3});
    CHECK(throws<std::out_of_range>([&] { p.finalize(); p.entry<int (*)()>(6); }));
    CHECK(p.executable());
    CHECK_EQ(p.entry<int (*)()>()(), 42);
    CHECK(throws<std::logic_error>([&] { p.push({0x90}); }));
    p.finalize();  // idempotent

    // Moves hand over the mapping.
    MemoryPages m = std::move(p);
    CHECK_EQ(m.entry<int (*)()>()(), 42);
    CHECK(throws<std::logic_error>([&] { p.push({0x90}); }));

    // W^X for real: the kernel refuses the forbidden half of each state.
    CHECK_EQ(dies_with([&] {
                 auto* code = const_cast<std::uint8_t*>(m.data());
                 *static_cast<volatile std::uint8_t*>(code) = 0xC3;  // write to executable pages
             }),
             SIGSEGV);
    CHECK_EQ(dies_with([] {
                 MemoryPages w(1);
                 w.push({0xC3});
                 // Jump into pages that are still writable (and so not executable).
                 reinterpret_cast<void (*)()>(const_cast<std::uint8_t*>(w.data()))();
             }),
             SIGSEGV);
}

// ------------------------------------------------------------ expressions

static const I kMin = std::numeric_limits<I>::min();
static const I kMax = std::numeric_limits<I>::max();

static I run(const std::string& src, std::vector<std::string> params = {}, std::vector<I> args = {},
             const Functions& fns = {}) {
    auto tree = parse(src, params, fns);
    I want = interpret(*tree, args);
    I got = compile(*tree, static_cast<unsigned>(params.size()))(args);
    if (got != want) {
        ++g_failures;
        std::cerr << "FAIL jit/interp disagree on '" << src << "': " << got << " vs " << want << "\n";
    }
    return got;
}

// Helpers the expressions call. They see arbitrary 64-bit values, so they
// wrap with unsigned arithmetic instead of overflowing (UB) like plain int64 math.
using U = std::uint64_t;
static I f_add3(I a, I b, I c) { return static_cast<I>(U(a) + U(b) + U(c)); }
static I f_digits(I a, I b, I c, I d, I e, I f) {
    return static_cast<I>(U(a) * 100000 + U(b) * 10000 + U(c) * 1000 + U(d) * 100 + U(e) * 10 + U(f));
}
static I f_seven() { return 7; }
static I f_neg(I a) { return static_cast<I>(0 - U(a)); }

// Returns rsp as it was on entry to this function. Must be 8 mod 16 if the
// caller kept the ABI's alignment (it was 0 mod 16 at the call instruction).
extern "C" I rsp_at_entry();
asm(".text\n.globl rsp_at_entry\nrsp_at_entry:\n  mov %rsp, %rax\n  ret\n");

static void test_semantics() {
    CHECK_EQ(run("1 + 2 * 3"), 7);
    CHECK_EQ(run("(1 + 2) * 3"), 9);
    CHECK_EQ(run("10 - 3 - 2"), 5);                     // left-assoc
    CHECK_EQ(run("100 / 10 / 5"), 2);
    CHECK_EQ(run("--5"), 5);
    CHECK_EQ(run("- -5"), 5);
    CHECK_EQ(run("-(2 + 3)"), -5);
    CHECK_EQ(run("2 - -3"), 5);
    CHECK_EQ(run("-7 / 2"), -3);                        // truncation toward zero
    CHECK_EQ(run("-7 % 2"), -1);
    CHECK_EQ(run("7 % -2"), 1);
    CHECK_EQ(run("x / 0", {"x"}, {5}), 0);
    CHECK_EQ(run("x % 0", {"x"}, {5}), 5);
    CHECK_EQ(run("x / y", {"x", "y"}, {kMin, -1}), kMin);  // would be SIGFPE as a bare idiv
    CHECK_EQ(run("x % y", {"x", "y"}, {kMin, -1}), 0);
    CHECK_EQ(run("x + 1", {"x"}, {kMax}), kMin);         // wraps
    CHECK_EQ(run("x * 2", {"x"}, {kMax}), -2);
    CHECK_EQ(run("-x", {"x"}, {kMin}), kMin);
    CHECK_EQ(run("-9223372036854775808"), kMin);
    CHECK_EQ(run("9223372036854775807"), kMax);
    CHECK_EQ(run("4294967296 * 4294967296"), 0);
    CHECK_EQ(run("2147483648"), 2147483648LL);          // needs the movabs form
    CHECK_EQ(run("-2147483648"), -2147483648LL);
    CHECK_EQ(run("0"), 0);
    CHECK_EQ(run("1 < 2"), 1);
    CHECK_EQ(run("2 <= 2"), 1);
    CHECK_EQ(run("3 > 4"), 0);
    CHECK_EQ(run("3 >= 4"), 0);
    CHECK_EQ(run("3 == 3"), 1);
    CHECK_EQ(run("3 != 3"), 0);
    CHECK_EQ(run("x < y", {"x", "y"}, {-1, 1}), 1);      // signed compare
    CHECK_EQ(run("(1 < 2) + (2 < 1) * 10 + (1 == 1) * 100"), 101);
    CHECK_EQ(run("a+b+c+d+e+f", {"a", "b", "c", "d", "e", "f"}, {1, 2, 3, 4, 5, 6}), 21);
    CHECK_EQ(run("f-a", {"a", "b", "c", "d", "e", "f"}, {1, 2, 3, 4, 5, 6}), 5);
    CHECK_EQ(run(" x*x   + 3 * y ", {"x", "y"}, {4, 5}), 31);
    CHECK_EQ(run("_a1 * 2", {"_a1"}, {21}), 42);

    // a == (a / b) * b + a % b for every edge pair.
    const I edge[] = {0, 1, -1, 2, -2, 3, -3, 7, -7, kMin, kMax, kMin + 1, kMax - 1};
    for (I a : edge)
        for (I b : edge) {
            I q = run("a / b", {"a", "b"}, {a, b});
            I r = run("a % b", {"a", "b"}, {a, b});
            I back = static_cast<I>(static_cast<std::uint64_t>(q) * static_cast<std::uint64_t>(b) +
                                    static_cast<std::uint64_t>(r));
            CHECK_EQ(back, a);
        }
}

static void test_calls() {
    Functions fns = {{"add3", extern_fn(f_add3)},     {"digits", extern_fn(f_digits)},
                     {"seven", extern_fn(f_seven)},   {"neg", extern_fn(f_neg)},
                     {"probe", extern_fn(rsp_at_entry)}};
    CHECK_EQ(run("seven()", {}, {}, fns), 7);
    CHECK_EQ(run("add3(1, 2, 3) * 2", {}, {}, fns), 12);
    CHECK_EQ(run("digits(1,2,3,4,5,6)", {}, {}, fns), 123456);  // argument order into rdi..r9
    CHECK_EQ(run("digits(f,e,d,c,b,a)", {"a", "b", "c", "d", "e", "f"}, {1, 2, 3, 4, 5, 6}, fns), 654321);
    CHECK_EQ(run("neg(neg(x)) + add3(x, neg(x), seven())", {"x"}, {9}, fns), 16);
    CHECK_EQ(run("digits(add3(1,0,0), 2, neg(-3), 4, add3(1,1,3), seven()-1)", {}, {}, fns), 123456);

    // Alignment at every call, at many push depths and frame sizes.
    int aligned = 0, total = 0;
    std::vector<std::string> names = {"a", "b", "c", "d", "e", "f"};
    for (unsigned np = 0; np <= 6; ++np) {
        std::vector<std::string> ps(names.begin(), names.begin() + np);
        std::vector<I> args(np, 1);
        std::string e = "probe()";
        for (int depth = 0; depth < 8; ++depth) {
            auto c = compile(e + " % 16", ps, fns);
            ++total;
            aligned += c(args) == 8;
            e = "(0 + " + e + ")";  // one more value pushed around the call
        }
        auto c = compile("add3(1, probe() % 16, 2) - 3", ps, fns);  // with pending args pushed
        ++total;
        aligned += c(args) == 8;
    }
    CHECK_EQ(aligned, total);

    CHECK(throws<ParseError>([&] { parse("add3(1, 2)", {}, fns); }));
    CHECK(throws<ParseError>([&] { parse("add3(1, 2, 3, 4)", {}, fns); }));
    CHECK(throws<ParseError>([&] { parse("nope(1)", {}, fns); }));
    CHECK(throws<ParseError>([&] { parse("add3(1, 2,)", {}, fns); }));
}

static void test_errors() {
    for (const char* bad : {"", "1 +", "(1", "1)", "1 2", "x", "1 < 2 < 3", "1 <= 2 == 1", "9223372036854775808",
                            "-9223372036854775809", "12ab", "1 $ 2", "()", "-", "1 +* 2", "f()"}) {
        bool threw = throws<ParseError>([&] { parse(bad, {}); });
        if (!threw) std::fprintf(stderr, "  expected a parse error for '%s'\n", bad);
        CHECK(threw);
    }
    try {
        parse("1 + foo", {"x"});
        CHECK(false);
    } catch (const ParseError& e) {
        CHECK_EQ(e.pos, 4u);
        CHECK(std::string(e.what()).find("unknown name 'foo'") != std::string::npos);
    }
    CHECK(throws<std::invalid_argument>([] { parse("1", {"a", "b", "c", "d", "e", "f", "g"}); }));
    CHECK(throws<std::invalid_argument>([] { parse("1", {"a", "a"}); }));
    CHECK(throws<std::invalid_argument>([] { parse("1", {"1a"}); }));
    CHECK(throws<std::invalid_argument>([] { parse("1", {""}); }));
    CHECK(throws<std::invalid_argument>([] { compile("x", {"x"})({}); }));

    // Nesting: deep but legal works; past the limit is an error, not a crash.
    std::string deep = std::string(95, '(') + "1" + std::string(95, ')');
    CHECK_EQ(run(deep), 1);
    std::string deeper = std::string(100000, '(') + "1" + std::string(100000, ')');
    CHECK(throws<ParseError>([&] { parse(deeper, {}); }));
    CHECK(throws<ParseError>([&] { parse(std::string(100000, '-') + "1", {}); }));
    // Long but flat expressions are fine (no recursion per term).
    std::string longsum = "0";
    for (int i = 1; i <= 5000; ++i) longsum += "+" + std::to_string(i);
    CHECK_EQ(run(longsum), 5000 * 5001 / 2);
    std::string toolong = "0";
    for (int i = 1; i <= 20000; ++i) toolong += "+1";
    CHECK(throws<ParseError>([&] { parse(toolong, {}); }));
}

// Random expressions: the JIT must agree with the interpreter everywhere.
static std::string random_expr(std::mt19937_64& rng, int depth, unsigned np) {
    static const char* const ops[] = {"+", "-", "*", "/", "%", "<", "<=", ">", ">=", "==", "!="};
    std::uniform_int_distribution<int> pick(0, 9);
    int k = depth <= 0 ? pick(rng) % 3 : pick(rng);
    if (k == 0 || (k <= 2 && np == 0)) {
        static const I lits[] = {0, 1, 2, 3, 7, 10, 255, 65536, 2147483647, 2147483648LL, kMax};
        I v = lits[rng() % (sizeof lits / sizeof lits[0])];
        return std::to_string(v);
    }
    if (k == 1 || k == 2) return std::string(1, static_cast<char>('a' + rng() % np));
    if (k == 3) return "-(" + random_expr(rng, depth - 1, np) + ")";
    if (k == 4) return "add3(" + random_expr(rng, depth - 1, np) + ", " + random_expr(rng, depth - 1, np) + ", " +
                       random_expr(rng, depth - 1, np) + ")";
    const char* op = ops[rng() % (sizeof ops / sizeof ops[0])];
    return "(" + random_expr(rng, depth - 1, np) + " " + op + " " + random_expr(rng, depth - 1, np) + ")";
}

static void test_random_differential() {
    std::mt19937_64 rng(20261215);
    Functions fns = {{"add3", extern_fn(f_add3)}};
    const std::vector<std::string> names = {"a", "b", "c", "d", "e", "f"};
    const I interesting[] = {0, 1, -1, 2, -2, kMin, kMax, kMin + 1, 1000003, -77};
    int exprs = 0, evals = 0, mismatches = 0;
    for (int t = 0; t < 1500; ++t) {
        unsigned np = static_cast<unsigned>(rng() % 7);
        std::vector<std::string> ps(names.begin(), names.begin() + np);
        std::string src = random_expr(rng, 1 + static_cast<int>(rng() % 6), np);
        auto tree = parse(src, ps, fns);
        auto fn = compile(*tree, np);
        ++exprs;
        for (int k = 0; k < 20; ++k) {
            std::vector<I> args(np);
            for (auto& v : args) v = (rng() & 1) ? interesting[rng() % 10] : static_cast<I>(rng());
            ++evals;
            if (fn(args) != interpret(*tree, args)) {
                if (++mismatches <= 5) std::cerr << "FAIL random: " << src << "\n";
            }
        }
    }
    CHECK_EQ(mismatches, 0);
    std::printf("  differential: %d random expressions, %d evaluations, JIT == interpreter\n", exprs, evals);
}

// Arbitrary input to the parser: an answer or a ParseError, never a crash.
static void test_parser_fuzz() {
    std::mt19937_64 rng(7);
    const std::string alphabet = "0123456789xy+-*/%()<>=! ,abs_\t";
    Functions fns = {{"abs", extern_fn(f_neg)}};
    int parsed = 0, rejected = 0;
    for (int t = 0; t < 20000; ++t) {
        std::string s;
        std::size_t len = rng() % 24;
        for (std::size_t i = 0; i < len; ++i) s += alphabet[rng() % alphabet.size()];
        try {
            auto tree = parse(s, {"x", "y"}, fns);
            auto fn = compile(*tree, 2);
            I x = static_cast<I>(rng()), y = static_cast<I>(rng() % 5) - 2;
            CHECK_EQ(fn({x, y}), interpret(*tree, {x, y}));
            ++parsed;
        } catch (const ParseError&) {
            ++rejected;
        }
    }
    std::printf("  parser fuzz: %d accepted, %d rejected cleanly\n", parsed, rejected);
}

static void test_codegen_shape() {
    // The generated code is a normal function: prologue, epilogue, one ret.
    auto tree = parse("x + 1", {"x"});
    auto code = codegen(*tree, 1);
    CHECK_EQ(int(code.front()), 0x55);  // push rbp
    CHECK_EQ(int(code.back()), 0xC3);   // ret
    auto c = compile(*tree, 1);
    CHECK(c.code().executable());
    CHECK_EQ(c.arity(), 1u);
    CHECK_EQ(c.code().size(), code.size());
}

int main() {
    test_assembler_matches_gnu_as();
    test_assembler_labels();
    test_memory_pages();
    test_semantics();
    test_calls();
    test_errors();
    test_codegen_shape();
    test_random_differential();
    test_parser_fuzz();
    if (std::system(("rm -rf " + tmpdir()).c_str()) != 0) std::fprintf(stderr, "could not remove %s\n", tmpdir().c_str());
    std::printf("%d checks, %d failures\n", g_checks, g_failures);
    return g_failures ? 1 : 0;
}
