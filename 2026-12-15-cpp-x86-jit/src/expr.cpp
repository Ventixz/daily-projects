#include "expr.hpp"

#include <cctype>
#include <set>

#include "assembler.hpp"

namespace jit {

// ---------------------------------------------------------------- parsing

namespace {

// Limits, so hostile input can't overflow our stack: the parser, code
// generator, interpreter and destructor all recurse over the tree.
constexpr int kMaxDepth = 200;            // grammar recursion (about 100 levels of parentheses)
constexpr std::size_t kMaxNodes = 20000;  // a flat a+b+c+... is a chain this deep

bool is_ident_start(char c) { return std::isalpha(static_cast<unsigned char>(c)) || c == '_'; }
bool is_ident_char(char c) { return std::isalnum(static_cast<unsigned char>(c)) || c == '_'; }

class Parser {
public:
    Parser(const std::string& s, const std::vector<std::string>& params, const Functions& fns)
        : s_(s), params_(params), fns_(fns) {}

    std::unique_ptr<Node> run() {
        auto n = expr();
        skip_ws();
        if (i_ != s_.size()) fail("unexpected '" + std::string(1, s_[i_]) + "'");
        return n;
    }

private:
    [[noreturn]] void fail(const std::string& m) const { throw ParseError(m, i_); }

    void skip_ws() {
        while (i_ < s_.size() && std::isspace(static_cast<unsigned char>(s_[i_]))) ++i_;
    }
    bool eat(const char* tok) {
        skip_ws();
        std::size_t n = std::char_traits<char>::length(tok);
        if (s_.compare(i_, n, tok) == 0) {
            i_ += n;
            return true;
        }
        return false;
    }

    struct Depth {
        Parser& p;
        explicit Depth(Parser& p) : p(p) {
            if (++p.depth_ > kMaxDepth) p.fail("expression nested too deeply");
        }
        ~Depth() { --p.depth_; }
    };

    std::unique_ptr<Node> node() {
        if (++nodes_ > kMaxNodes) fail("expression too large");
        return std::make_unique<Node>();
    }

    std::unique_ptr<Node> bin(std::string op, std::unique_ptr<Node> a, std::unique_ptr<Node> b) {
        auto n = node();
        n->kind = Node::Bin;
        n->op = std::move(op);
        n->kids.push_back(std::move(a));
        n->kids.push_back(std::move(b));
        return n;
    }

    std::unique_ptr<Node> expr() {
        Depth d(*this);
        auto lhs = sum();
        // Longer tokens first so "<=" isn't read as "<".
        for (const char* op : {"<=", ">=", "==", "!=", "<", ">"}) {
            if (eat(op)) {
                auto rhs = sum();
                skip_ws();
                for (const char* again : {"<", ">", "=", "!"})
                    if (s_.compare(i_, 1, again) == 0) fail("comparisons don't chain; use parentheses");
                return bin(op, std::move(lhs), std::move(rhs));
            }
        }
        return lhs;
    }

    std::unique_ptr<Node> sum() {
        auto n = product();
        for (;;) {
            if (eat("+")) n = bin("+", std::move(n), product());
            else if (eat("-")) n = bin("-", std::move(n), product());
            else return n;
        }
    }

    std::unique_ptr<Node> product() {
        auto n = unary();
        for (;;) {
            if (eat("*")) n = bin("*", std::move(n), unary());
            else if (eat("/")) n = bin("/", std::move(n), unary());
            else if (eat("%")) n = bin("%", std::move(n), unary());
            else return n;
        }
    }

    std::unique_ptr<Node> unary() {
        Depth d(*this);
        if (eat("-")) {
            skip_ws();
            // "-9223372036854775808" is a literal, not the negation of an out-of-range one.
            if (i_ < s_.size() && std::isdigit(static_cast<unsigned char>(s_[i_]))) return number(true);
            auto n = node();
            n->kind = Node::Neg;
            n->kids.push_back(unary());
            return n;
        }
        return primary();
    }

    std::unique_ptr<Node> number(bool negative) {
        const std::size_t start = i_;
        // Accumulate as unsigned; the magnitude limit is 2^63 for negatives, 2^63-1 otherwise.
        const std::uint64_t limit = negative ? (std::uint64_t{1} << 63) : (std::uint64_t{1} << 63) - 1;
        std::uint64_t v = 0;
        while (i_ < s_.size() && std::isdigit(static_cast<unsigned char>(s_[i_]))) {
            std::uint64_t digit = static_cast<std::uint64_t>(s_[i_] - '0');
            if (v > (limit - digit) / 10) {
                i_ = start;
                fail("integer literal out of range");
            }
            v = v * 10 + digit;
            ++i_;
        }
        if (i_ < s_.size() && is_ident_char(s_[i_])) fail("bad number");
        auto n = node();
        n->kind = Node::Num;
        n->value = static_cast<std::int64_t>(negative ? (0 - v) : v);
        return n;
    }

    std::unique_ptr<Node> primary() {
        skip_ws();
        if (i_ >= s_.size()) fail("unexpected end of expression");
        char c = s_[i_];
        if (std::isdigit(static_cast<unsigned char>(c))) return number(false);
        if (c == '(') {
            ++i_;
            auto n = expr();
            if (!eat(")")) fail("expected ')'");
            return n;
        }
        if (is_ident_start(c)) {
            const std::size_t start = i_;
            while (i_ < s_.size() && is_ident_char(s_[i_])) ++i_;
            std::string name = s_.substr(start, i_ - start);
            if (eat("(")) return call(name, start);
            for (unsigned k = 0; k < params_.size(); ++k) {
                if (params_[k] == name) {
                    auto n = node();
                    n->kind = Node::Param;
                    n->index = k;
                    return n;
                }
            }
            i_ = start;
            fail("unknown name '" + name + "'");
        }
        fail("unexpected '" + std::string(1, c) + "'");
    }

    std::unique_ptr<Node> call(const std::string& name, std::size_t start) {
        auto it = fns_.find(name);
        if (it == fns_.end()) {
            i_ = start;
            fail("unknown function '" + name + "'");
        }
        auto n = node();
        n->kind = Node::Call;
        n->fn = it->second;
        n->name = name;
        if (!eat(")")) {
            do n->kids.push_back(expr());
            while (eat(","));
            if (!eat(")")) fail("expected ')' or ','");
        }
        if (n->kids.size() != n->fn.arity) {
            i_ = start;
            fail("'" + name + "' takes " + std::to_string(n->fn.arity) + " argument(s), got " +
                 std::to_string(n->kids.size()));
        }
        return n;
    }

    const std::string& s_;
    const std::vector<std::string>& params_;
    const Functions& fns_;
    std::size_t i_ = 0;
    int depth_ = 0;
    std::size_t nodes_ = 0;
};

void check_names(const std::vector<std::string>& params, const Functions& fns) {
    if (params.size() > kMaxParams) throw std::invalid_argument("at most 6 parameters");
    std::set<std::string> seen;
    for (const auto& p : params) {
        if (p.empty() || !is_ident_start(p[0])) throw std::invalid_argument("bad parameter name '" + p + "'");
        for (char c : p)
            if (!is_ident_char(c)) throw std::invalid_argument("bad parameter name '" + p + "'");
        if (!seen.insert(p).second) throw std::invalid_argument("duplicate parameter '" + p + "'");
    }
    for (const auto& [name, fn] : fns) {
        if (!fn.address) throw std::invalid_argument("function '" + name + "' has no address");
        if (fn.arity > kMaxParams) throw std::invalid_argument("function '" + name + "' takes too many arguments");
    }
}

}  // namespace

std::unique_ptr<Node> parse(const std::string& src, const std::vector<std::string>& params, const Functions& fns) {
    check_names(params, fns);
    return Parser(src, params, fns).run();
}

// ---------------------------------------------------------------- reference semantics

std::int64_t apply_op(const std::string& op, std::int64_t a, std::int64_t b) {
    using U = std::uint64_t;
    if (op == "+") return static_cast<std::int64_t>(U(a) + U(b));
    if (op == "-") return static_cast<std::int64_t>(U(a) - U(b));
    if (op == "*") return static_cast<std::int64_t>(U(a) * U(b));
    if (op == "/") {
        if (b == 0) return 0;
        if (b == -1) return static_cast<std::int64_t>(0 - U(a));  // INT64_MIN stays INT64_MIN
        return a / b;
    }
    if (op == "%") {
        if (b == 0) return a;
        if (b == -1) return 0;
        return a % b;
    }
    if (op == "<") return a < b;
    if (op == "<=") return a <= b;
    if (op == ">") return a > b;
    if (op == ">=") return a >= b;
    if (op == "==") return a == b;
    if (op == "!=") return a != b;
    throw std::logic_error("unknown operator " + op);
}

namespace {
std::int64_t call_extern(ExternFn f, const std::vector<std::int64_t>& a) {
    using I = std::int64_t;
    const void* p = f.address;
    switch (f.arity) {
        case 0: return reinterpret_cast<I (*)()>(p)();
        case 1: return reinterpret_cast<I (*)(I)>(p)(a[0]);
        case 2: return reinterpret_cast<I (*)(I, I)>(p)(a[0], a[1]);
        case 3: return reinterpret_cast<I (*)(I, I, I)>(p)(a[0], a[1], a[2]);
        case 4: return reinterpret_cast<I (*)(I, I, I, I)>(p)(a[0], a[1], a[2], a[3]);
        case 5: return reinterpret_cast<I (*)(I, I, I, I, I)>(p)(a[0], a[1], a[2], a[3], a[4]);
        case 6: return reinterpret_cast<I (*)(I, I, I, I, I, I)>(p)(a[0], a[1], a[2], a[3], a[4], a[5]);
    }
    throw std::logic_error("bad arity");
}
}  // namespace

std::int64_t interpret(const Node& n, const std::vector<std::int64_t>& args) {
    switch (n.kind) {
        case Node::Num: return n.value;
        case Node::Param: return args.at(n.index);
        case Node::Neg: return static_cast<std::int64_t>(0 - static_cast<std::uint64_t>(interpret(*n.kids[0], args)));
        case Node::Bin: {
            std::int64_t a = interpret(*n.kids[0], args);
            std::int64_t b = interpret(*n.kids[1], args);
            return apply_op(n.op, a, b);
        }
        case Node::Call: {
            std::vector<std::int64_t> vals;
            for (const auto& k : n.kids) vals.push_back(interpret(*k, args));
            return call_extern(n.fn, vals);
        }
    }
    throw std::logic_error("bad node");
}

// ---------------------------------------------------------------- code generation
//
// A stack machine on the native stack: every node leaves its value in rax;
// a binary node saves its left value with push while computing the right one.
//
// Frame:  [rbp-8*(i+1)] = parameter i, copied out of its argument register
//         in the prologue so calls can reuse those registers.
//
// The System V ABI wants rsp 16-byte aligned at every call. After the
// prologue rsp is aligned, and the code generator counts its own pushes, so it
// knows the alignment statically at each call and pads with 8 bytes if needed.

namespace {

constexpr Reg kArgRegs[kMaxParams] = {RDI, RSI, RDX, RCX, R8, R9};

class CodeGen {
public:
    explicit CodeGen(unsigned nparams) : nparams_(nparams) {}

    std::vector<std::uint8_t> run(const Node& root) {
        a_.push(RBP);
        a_.mov(RBP, RSP);
        const std::int32_t frame = static_cast<std::int32_t>((nparams_ * 8 + 15) / 16 * 16);
        if (frame) a_.sub_imm(RSP, frame);
        for (unsigned i = 0; i < nparams_; ++i) a_.store(slot(i), kArgRegs[i]);
        gen(root);
        if (depth_ != 0) throw std::logic_error("codegen: unbalanced stack");
        a_.mov(RSP, RBP);  // leave
        a_.pop(RBP);
        a_.ret();
        return a_.finish();
    }

private:
    static Mem slot(unsigned i) { return Mem{RBP, -8 * static_cast<std::int32_t>(i + 1)}; }

    void push(Reg r) {
        a_.push(r);
        ++depth_;
    }
    void pop(Reg r) {
        a_.pop(r);
        --depth_;
    }

    void gen(const Node& n) {
        switch (n.kind) {
            case Node::Num:
                if (n.value == 0) a_.xor_(RAX, RAX);
                else a_.mov_imm(RAX, n.value);
                return;
            case Node::Param:
                a_.load(RAX, slot(n.index));
                return;
            case Node::Neg:
                gen(*n.kids[0]);
                a_.neg(RAX);
                return;
            case Node::Bin:
                gen(*n.kids[0]);
                push(RAX);
                gen(*n.kids[1]);
                a_.mov(RCX, RAX);  // rcx = right
                pop(RAX);          // rax = left
                binop(n.op);
                return;
            case Node::Call:
                call(n);
                return;
        }
    }

    void binop(const std::string& op) {
        if (op == "+") return a_.add(RAX, RCX);
        if (op == "-") return a_.sub(RAX, RCX);
        if (op == "*") return a_.imul(RAX, RCX);
        if (op == "/" || op == "%") return divide(op == "%");
        static const std::map<std::string, Cond> conds = {{"<", L},  {"<=", LE}, {">", G},
                                                          {">=", GE}, {"==", E}, {"!=", NE}};
        auto it = conds.find(op);
        if (it == conds.end()) throw std::logic_error("codegen: unknown operator " + op);
        a_.cmp(RAX, RCX);
        a_.setcc(it->second, RAX);
        a_.movzx_8(RAX, RAX);
    }

    // idiv raises #DE (SIGFPE) for a zero divisor and for INT64_MIN / -1, so
    // both are handled before it is reached.
    void divide(bool remainder) {
        auto nonzero = a_.new_label(), normal = a_.new_label(), done = a_.new_label();
        a_.test(RCX, RCX);
        a_.jcc(NE, nonzero);
        if (!remainder) a_.xor_(RAX, RAX);  // a / 0 = 0;  a % 0 = a (rax unchanged)
        a_.jmp(done);

        a_.bind(nonzero);
        a_.cmp_imm(RCX, -1);
        a_.jcc(NE, normal);
        if (remainder) a_.xor_(RAX, RAX);  // a % -1 = 0
        else a_.neg(RAX);                  // a / -1 = -a, wrapping
        a_.jmp(done);

        a_.bind(normal);
        a_.cqo();
        a_.idiv(RCX);
        if (remainder) a_.mov(RAX, RDX);
        a_.bind(done);
    }

    void call(const Node& n) {
        const unsigned argc = static_cast<unsigned>(n.kids.size());
        for (const auto& k : n.kids) {
            gen(*k);
            push(RAX);
        }
        for (unsigned i = argc; i-- > 0;) pop(kArgRegs[i]);
        const bool pad = depth_ % 2 != 0;
        if (pad) a_.sub_imm(RSP, 8);
        a_.mov_imm64(RAX, reinterpret_cast<std::uint64_t>(n.fn.address));
        a_.call(RAX);
        if (pad) a_.add_imm(RSP, 8);
    }

    Assembler a_;
    unsigned nparams_;
    int depth_ = 0;  // pushes outstanding since the prologue
};

}  // namespace

std::vector<std::uint8_t> codegen(const Node& root, unsigned nparams) {
    if (nparams > kMaxParams) throw std::invalid_argument("at most 6 parameters");
    return CodeGen(nparams).run(root);
}

Compiled compile(const Node& root, unsigned nparams) {
    std::vector<std::uint8_t> bytes = codegen(root, nparams);
    MemoryPages pages(bytes.size());
    pages.push(bytes);
    pages.finalize();
    return Compiled(std::move(pages), nparams);
}

Compiled compile(const std::string& src, const std::vector<std::string>& params, const Functions& fns) {
    auto tree = parse(src, params, fns);
    return compile(*tree, static_cast<unsigned>(params.size()));
}

std::int64_t Compiled::operator()(const std::vector<std::int64_t>& a) const {
    if (a.size() != nparams_)
        throw std::invalid_argument("expected " + std::to_string(nparams_) + " argument(s), got " +
                                    std::to_string(a.size()));
    using I = std::int64_t;
    switch (nparams_) {
        case 0: return code_.entry<I (*)()>()();
        case 1: return code_.entry<I (*)(I)>()(a[0]);
        case 2: return code_.entry<I (*)(I, I)>()(a[0], a[1]);
        case 3: return code_.entry<I (*)(I, I, I)>()(a[0], a[1], a[2]);
        case 4: return code_.entry<I (*)(I, I, I, I)>()(a[0], a[1], a[2], a[3]);
        case 5: return code_.entry<I (*)(I, I, I, I, I)>()(a[0], a[1], a[2], a[3], a[4]);
        case 6: return code_.entry<I (*)(I, I, I, I, I, I)>()(a[0], a[1], a[2], a[3], a[4], a[5]);
    }
    throw std::logic_error("bad arity");
}

}  // namespace jit
