#include "assembler.hpp"

#include <cstring>
#include <limits>
#include <stdexcept>

namespace jit {

namespace {
const char* const kReg64[] = {"rax", "rcx", "rdx", "rbx", "rsp", "rbp", "rsi", "rdi",
                              "r8",  "r9",  "r10", "r11", "r12", "r13", "r14", "r15"};
const char* const kReg8[] = {"al",  "cl",  "dl",   "bl",   "spl",  "bpl",  "sil",  "dil",
                             "r8b", "r9b", "r10b", "r11b", "r12b", "r13b", "r14b", "r15b"};
const char* const kCond[] = {"o", "no", "b", "ae", "e", "ne", "be", "a",
                             "s", "ns", "p", "np", "l", "ge", "le", "g"};
bool fits8(std::int64_t v) { return v >= -128 && v <= 127; }
}  // namespace

const char* reg_name(Reg r) { return kReg64[r & 15]; }
const char* reg8_name(Reg r) { return kReg8[r & 15]; }
const char* cond_name(Cond c) { return kCond[c & 15]; }

void Assembler::emit32(std::uint32_t v) {
    for (int i = 0; i < 4; ++i) emit(static_cast<std::uint8_t>(v >> (8 * i)));
}
void Assembler::emit64(std::uint64_t v) {
    for (int i = 0; i < 8; ++i) emit(static_cast<std::uint8_t>(v >> (8 * i)));
}

// REX = 0100WRXB. R extends ModRM.reg, X extends SIB.index, B extends
// ModRM.rm / SIB.base / the register in the opcode. Omitted when it would be
// a bare 0x40, unless forced (needed to address spl/bpl/sil/dil as bytes).
void Assembler::rex(bool w, std::uint8_t reg, std::uint8_t index, std::uint8_t rm, bool force) {
    std::uint8_t b = 0x40 | (w << 3) | (((reg >> 3) & 1) << 2) | (((index >> 3) & 1) << 1) | ((rm >> 3) & 1);
    if (b != 0x40 || force) emit(b);
}

void Assembler::modrm_rr(std::uint8_t reg, std::uint8_t rm) { emit(0xC0 | ((reg & 7) << 3) | (rm & 7)); }

void Assembler::modrm_mem(std::uint8_t reg, Mem m) {
    const std::uint8_t base = m.base & 7;
    std::uint8_t mod;
    // rbp/r13 with mod=00 means rip-relative / disp32-only, so they always need a displacement.
    if (m.disp == 0 && base != 5) mod = 0;
    else if (fits8(m.disp)) mod = 1;
    else mod = 2;
    emit((mod << 6) | ((reg & 7) << 3) | base);
    // rsp/r12 in the rm field means "a SIB byte follows"; SIB 0x24 = no index, base rsp/r12.
    if (base == 4) emit(0x24);
    if (mod == 1) emit(static_cast<std::uint8_t>(m.disp));
    else if (mod == 2) emit32(static_cast<std::uint32_t>(m.disp));
}

void Assembler::alu_rr(std::uint8_t opcode, Reg dst, Reg src) {
    rex(true, src, 0, dst);
    emit(opcode);
    modrm_rr(src, dst);
}

void Assembler::alu_imm(std::uint8_t ext, Reg dst, std::int32_t imm) {
    rex(true, 0, 0, dst);
    if (fits8(imm)) {
        emit(0x83);
        modrm_rr(ext, dst);
        emit(static_cast<std::uint8_t>(imm));
    } else if (dst == RAX) {
        emit((ext << 3) | 5);  // short form for rax: 05 / 2D / 3D id (what GNU as picks)
        emit32(static_cast<std::uint32_t>(imm));
    } else {
        emit(0x81);
        modrm_rr(ext, dst);
        emit32(static_cast<std::uint32_t>(imm));
    }
}

void Assembler::mov(Reg dst, Reg src) { alu_rr(0x89, dst, src); }

void Assembler::mov_imm64(Reg dst, std::uint64_t imm) {
    rex(true, 0, 0, dst);
    emit(0xB8 + (dst & 7));
    emit64(imm);
}

void Assembler::mov_imm32(Reg dst, std::int32_t imm) {
    rex(true, 0, 0, dst);
    emit(0xC7);
    modrm_rr(0, dst);
    emit32(static_cast<std::uint32_t>(imm));
}

void Assembler::mov_imm(Reg dst, std::int64_t imm) {
    if (imm >= std::numeric_limits<std::int32_t>::min() && imm <= std::numeric_limits<std::int32_t>::max())
        mov_imm32(dst, static_cast<std::int32_t>(imm));
    else
        mov_imm64(dst, static_cast<std::uint64_t>(imm));
}

void Assembler::load(Reg dst, Mem src) {
    rex(true, dst, 0, src.base);
    emit(0x8B);
    modrm_mem(dst, src);
}

void Assembler::store(Mem dst, Reg src) {
    rex(true, src, 0, dst.base);
    emit(0x89);
    modrm_mem(src, dst);
}

void Assembler::lea_rip(Reg dst, Label target) {
    check(target);
    rex(true, dst, 0, 0);
    emit(0x8D);
    emit(((dst & 7) << 3) | 5);  // mod=00 rm=101: [rip + disp32]
    rel32_to(target);
}

void Assembler::movzx_8(Reg dst, Reg src) {
    rex(false, dst, 0, src, src >= RSP && src <= RDI);
    emit(0x0F);
    emit(0xB6);
    modrm_rr(dst, src);
}

void Assembler::add(Reg d, Reg s) { alu_rr(0x01, d, s); }
void Assembler::sub(Reg d, Reg s) { alu_rr(0x29, d, s); }
void Assembler::and_(Reg d, Reg s) { alu_rr(0x21, d, s); }
void Assembler::or_(Reg d, Reg s) { alu_rr(0x09, d, s); }
void Assembler::xor_(Reg d, Reg s) { alu_rr(0x31, d, s); }
void Assembler::cmp(Reg a, Reg b) { alu_rr(0x39, a, b); }
void Assembler::test(Reg a, Reg b) { alu_rr(0x85, a, b); }

void Assembler::imul(Reg dst, Reg src) {
    rex(true, dst, 0, src);
    emit(0x0F);
    emit(0xAF);
    modrm_rr(dst, src);
}

void Assembler::neg(Reg r) {
    rex(true, 0, 0, r);
    emit(0xF7);
    modrm_rr(3, r);
}

void Assembler::idiv(Reg d) {
    rex(true, 0, 0, d);
    emit(0xF7);
    modrm_rr(7, d);
}

void Assembler::cqo() {
    emit(0x48);
    emit(0x99);
}

void Assembler::add_imm(Reg d, std::int32_t imm) { alu_imm(0, d, imm); }
void Assembler::sub_imm(Reg d, std::int32_t imm) { alu_imm(5, d, imm); }
void Assembler::cmp_imm(Reg a, std::int32_t imm) { alu_imm(7, a, imm); }

void Assembler::setcc(Cond c, Reg dst8) {
    rex(false, 0, 0, dst8, dst8 >= RSP && dst8 <= RDI);
    emit(0x0F);
    emit(0x90 + c);
    modrm_rr(0, dst8);
}

void Assembler::push(Reg r) {
    rex(false, 0, 0, r);
    emit(0x50 + (r & 7));
}
void Assembler::pop(Reg r) {
    rex(false, 0, 0, r);
    emit(0x58 + (r & 7));
}

void Assembler::call(Reg t) {
    rex(false, 0, 0, t);
    emit(0xFF);
    modrm_rr(2, t);
}

void Assembler::ret() { emit(0xC3); }
void Assembler::syscall() {
    emit(0x0F);
    emit(0x05);
}
void Assembler::nop() { emit(0x90); }

Assembler::Label Assembler::new_label() {
    label_pos_.push_back(-1);
    return Label{label_pos_.size() - 1};
}

void Assembler::bind(Label l) {
    check(l);
    if (label_pos_[l.id] >= 0) throw std::logic_error("Assembler: label bound twice");
    label_pos_[l.id] = static_cast<std::int64_t>(code_.size());
}

void Assembler::check(Label l) const {
    if (l.id >= label_pos_.size()) throw std::logic_error("Assembler: unknown label");
}

void Assembler::rel32_to(Label l) {
    check(l);
    fixups_.push_back({code_.size(), l.id});
    emit32(0);
}

void Assembler::jmp(Label l) {
    check(l);  // before emitting anything, so a bad call leaves no half instruction
    emit(0xE9);
    rel32_to(l);
}

void Assembler::jcc(Cond c, Label l) {
    check(l);
    emit(0x0F);
    emit(0x80 + c);
    rel32_to(l);
}

void Assembler::bytes(const void* p, std::size_t n) {
    auto* b = static_cast<const std::uint8_t*>(p);
    code_.insert(code_.end(), b, b + n);
}

std::vector<std::uint8_t> Assembler::finish() {
    for (const Fixup& f : fixups_) {
        const std::int64_t target = label_pos_[f.label];
        if (target < 0) throw std::logic_error("Assembler: jump to a label that was never bound");
        // rel32 is relative to the end of the instruction, which for every
        // form here is the end of the 4-byte field.
        const std::int64_t rel = target - static_cast<std::int64_t>(f.at + 4);
        const auto v = static_cast<std::uint32_t>(static_cast<std::int32_t>(rel));
        std::memcpy(&code_[f.at], &v, 4);
    }
    return code_;
}

}  // namespace jit
