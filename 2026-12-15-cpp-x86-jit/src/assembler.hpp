// A small x86-64 encoder: just the instructions the demos and the expression
// compiler need, each producing the same bytes GNU as does (tests check this).
#pragma once
#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace jit {

enum Reg : std::uint8_t { RAX, RCX, RDX, RBX, RSP, RBP, RSI, RDI, R8, R9, R10, R11, R12, R13, R14, R15 };

// Condition codes, numbered as in the Jcc / SETcc opcodes.
enum Cond : std::uint8_t { O, NO, B, AE, E, NE, BE, A, S, NS, P, NP, L, GE, LE, G };

const char* reg_name(Reg r);         // "rax", "r8", ...
const char* reg8_name(Reg r);        // "al", "sil", "r8b", ...
const char* cond_name(Cond c);       // "e", "ne", "l", ...

// [base + disp]
struct Mem {
    Reg base;
    std::int32_t disp;
};

class Assembler {
public:
    struct Label {
        std::size_t id;
    };

    // Data moves
    void mov(Reg dst, Reg src);                  // mov  %src, %dst
    void mov_imm64(Reg dst, std::uint64_t imm);  // movabs $imm, %dst (always 10 bytes)
    void mov_imm32(Reg dst, std::int32_t imm);   // movq $imm, %dst (sign-extended)
    void mov_imm(Reg dst, std::int64_t imm);     // shortest of the two above
    void load(Reg dst, Mem src);                 // mov  disp(%base), %dst
    void store(Mem dst, Reg src);                // mov  %src, disp(%base)
    void lea_rip(Reg dst, Label target);         // lea  target(%rip), %dst
    void movzx_8(Reg dst, Reg src);              // movzbl %src8, %dst32 (zero-extends to 64)

    // Arithmetic: dst op= src
    void add(Reg dst, Reg src);
    void sub(Reg dst, Reg src);
    void and_(Reg dst, Reg src);
    void or_(Reg dst, Reg src);
    void xor_(Reg dst, Reg src);
    void cmp(Reg a, Reg b);          // flags from a - b   (AT&T: cmp %b, %a)
    void test(Reg a, Reg b);
    void imul(Reg dst, Reg src);
    void neg(Reg r);
    void idiv(Reg divisor);          // rdx:rax / divisor -> rax, rdx
    void cqo();                      // sign-extend rax into rdx
    void add_imm(Reg dst, std::int32_t imm);
    void sub_imm(Reg dst, std::int32_t imm);
    void cmp_imm(Reg a, std::int32_t imm);
    void setcc(Cond c, Reg dst8);

    // Stack and control flow
    void push(Reg r);
    void pop(Reg r);
    void call(Reg target);           // call *%target
    void ret();
    void syscall();
    void nop();

    // Labels. A label can be jumped to before or after it is bound; every
    // reference is a rel32 patched in finish().
    Label new_label();
    void bind(Label l);
    void jmp(Label l);
    void jcc(Cond c, Label l);

    // Raw bytes (e.g. a string the code points at with lea_rip).
    void bytes(const void* p, std::size_t n);

    std::size_t size() const { return code_.size(); }
    // Patch label references and return the machine code.
    // Throws if a referenced label was never bound.
    std::vector<std::uint8_t> finish();

private:
    void emit(std::uint8_t b) { code_.push_back(b); }
    void emit32(std::uint32_t v);
    void emit64(std::uint64_t v);
    void rex(bool w, std::uint8_t reg, std::uint8_t index, std::uint8_t rm, bool force = false);
    void modrm_rr(std::uint8_t reg, std::uint8_t rm);
    void modrm_mem(std::uint8_t reg, Mem m);
    void alu_rr(std::uint8_t opcode, Reg dst, Reg src);
    void alu_imm(std::uint8_t ext, Reg dst, std::int32_t imm);
    void rel32_to(Label l);
    void check(Label l) const;

    std::vector<std::uint8_t> code_;
    std::vector<std::int64_t> label_pos_;  // -1 while unbound
    struct Fixup {
        std::size_t at;    // offset of the rel32 field
        std::size_t label;
    };
    std::vector<Fixup> fixups_;
};

}  // namespace jit
