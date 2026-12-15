// Compile an expression to machine code and run it.
//   calc 'x*x + 3*y' 4 5            -> 31
//   calc --dump 'max(a, b) - 1' 7 9  -> hex dump of the generated code, then 8
// Names are taken from the expression in order of first appearance; the
// numbers after it are their values. Built-in functions: abs, max, min, pow.
#include <cctype>
#include <cerrno>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

#include "expr.hpp"

using namespace jit;

static std::int64_t f_abs(std::int64_t a) { return a < 0 ? static_cast<std::int64_t>(0 - static_cast<std::uint64_t>(a)) : a; }
static std::int64_t f_max(std::int64_t a, std::int64_t b) { return a > b ? a : b; }
static std::int64_t f_min(std::int64_t a, std::int64_t b) { return a < b ? a : b; }
static std::int64_t f_pow(std::int64_t b, std::int64_t e) {
    std::uint64_t r = 1, x = static_cast<std::uint64_t>(b);
    if (e < 0) return 0;
    while (e) {
        if (e & 1) r *= x;
        x *= x;
        e >>= 1;
    }
    return static_cast<std::int64_t>(r);
}

int main(int argc, char** argv) {
    bool dump = argc > 1 && std::strcmp(argv[1], "--dump") == 0;
    int first = dump ? 2 : 1;
    if (argc <= first) {
        std::fprintf(stderr, "usage: %s [--dump] EXPR [VALUES...]\n", argv[0]);
        return 2;
    }
    const std::string src = argv[first];
    Functions fns = {{"abs", extern_fn(f_abs)}, {"max", extern_fn(f_max)},
                     {"min", extern_fn(f_min)}, {"pow", extern_fn(f_pow)}};

    // Collect parameter names: identifiers not followed by '(' in source order.
    std::vector<std::string> params;
    for (std::size_t i = 0; i < src.size();) {
        if (std::isalpha(static_cast<unsigned char>(src[i])) || src[i] == '_') {
            std::size_t j = i;
            while (j < src.size() && (std::isalnum(static_cast<unsigned char>(src[j])) || src[j] == '_')) ++j;
            std::size_t k = j;
            while (k < src.size() && std::isspace(static_cast<unsigned char>(src[k]))) ++k;
            std::string name = src.substr(i, j - i);
            bool is_call = k < src.size() && src[k] == '(';
            bool seen = false;
            for (auto& p : params) seen |= p == name;
            if (!is_call && !seen) params.push_back(name);
            i = j;
        } else if (std::isdigit(static_cast<unsigned char>(src[i]))) {
            while (i < src.size() && std::isalnum(static_cast<unsigned char>(src[i]))) ++i;
        } else {
            ++i;
        }
    }

    try {
        if (params.size() > kMaxParams) throw std::invalid_argument("at most 6 variables");
        if (static_cast<std::size_t>(argc - first - 1) != params.size()) {
            std::string names;
            for (auto& p : params) names += (names.empty() ? "" : ", ") + p;
            std::fprintf(stderr, "expected %zu value(s) for: %s\n", params.size(), names.empty() ? "(none)" : names.c_str());
            return 2;
        }
        std::vector<std::int64_t> args;
        for (int i = first + 1; i < argc; ++i) {
            char* end = nullptr;
            errno = 0;
            long long v = std::strtoll(argv[i], &end, 10);
            if (errno || end == argv[i] || *end) throw std::invalid_argument(std::string("not an integer: ") + argv[i]);
            args.push_back(v);
        }
        Compiled fn = compile(src, params, fns);
        if (dump) {
            for (std::size_t i = 0; i < fn.code().size(); ++i)
                std::printf("%02x%s", fn.code().data()[i], (i % 16 == 15 || i + 1 == fn.code().size()) ? "\n" : " ");
        }
        std::printf("%lld\n", static_cast<long long>(fn(args)));
    } catch (const std::exception& e) {
        std::fprintf(stderr, "error: %s\n", e.what());
        return 1;
    }
}
