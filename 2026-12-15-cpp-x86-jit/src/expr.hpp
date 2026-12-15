// A tiny integer expression language, compiled to x86-64 with the Assembler.
//
//   expr    := sum (('<' | '<=' | '>' | '>=' | '==' | '!=') sum)?
//   sum     := product (('+' | '-') product)*
//   product := unary (('*' | '/' | '%') unary)*
//   unary   := '-' unary | primary
//   primary := number | param | name '(' [expr (',' expr)*] ')' | '(' expr ')'
//
// Every value is a 64-bit signed integer and arithmetic wraps (two's
// complement), so there is no undefined behaviour to inherit from C++:
//   a / 0 == 0, a % 0 == a, INT64_MIN / -1 == INT64_MIN, INT64_MIN % -1 == 0.
// Division truncates toward zero, and a == (a / b) * b + a % b always holds.
// Comparisons give 0 or 1.
#pragma once
#include <cstdint>
#include <map>
#include <memory>
#include <stdexcept>
#include <string>
#include <vector>

#include "memory_pages.hpp"

namespace jit {

constexpr std::size_t kMaxParams = 6;  // all passed in registers (System V)

class ParseError : public std::runtime_error {
public:
    ParseError(const std::string& msg, std::size_t pos)
        : std::runtime_error(msg + " at column " + std::to_string(pos + 1)), pos(pos) {}
    std::size_t pos;
};

// A C/C++ function the expressions may call: int64_t f(int64_t, ...), 0-6 args.
struct ExternFn {
    const void* address;
    unsigned arity;
};

template <typename... Args>
ExternFn extern_fn(std::int64_t (*f)(Args...)) {
    static_assert(sizeof...(Args) <= kMaxParams, "at most 6 arguments");
    return ExternFn{reinterpret_cast<const void*>(f), static_cast<unsigned>(sizeof...(Args))};
}

using Functions = std::map<std::string, ExternFn>;

struct Node {
    enum Kind { Num, Param, Neg, Bin, Call } kind;
    std::int64_t value = 0;  // Num
    unsigned index = 0;      // Param
    std::string op;          // Bin: + - * / % < <= > >= == !=
    ExternFn fn{};           // Call
    std::string name;        // Call (for messages)
    std::vector<std::unique_ptr<Node>> kids;
};

std::unique_ptr<Node> parse(const std::string& src, const std::vector<std::string>& params,
                            const Functions& fns = {});

// Tree-walking reference implementation, used to check the JIT.
std::int64_t interpret(const Node& n, const std::vector<std::int64_t>& args);

// The same semantics as a plain C++ function, for each binary operator.
std::int64_t apply_op(const std::string& op, std::int64_t a, std::int64_t b);

class Compiled {
public:
    Compiled(MemoryPages code, unsigned nparams) : code_(std::move(code)), nparams_(nparams) {}
    unsigned arity() const { return nparams_; }
    const MemoryPages& code() const { return code_; }
    std::int64_t operator()(const std::vector<std::int64_t>& args) const;

private:
    MemoryPages code_;
    unsigned nparams_;
};

// Generate machine code for the tree (no MemoryPages involved, so it can be
// disassembled or inspected).
std::vector<std::uint8_t> codegen(const Node& root, unsigned nparams);

Compiled compile(const Node& root, unsigned nparams);
Compiled compile(const std::string& src, const std::vector<std::string>& params, const Functions& fns = {});

}  // namespace jit
