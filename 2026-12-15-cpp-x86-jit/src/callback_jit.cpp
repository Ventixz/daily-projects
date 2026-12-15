// Part 2: generated code calling back into C++.
// We build `void greet(const char* name)` at run time. It calls a C++
// function through an absolute address baked into the code (mov imm64 + call
// via register, since a rel32 call can't reach an arbitrary 64-bit address),
// keeping rsp 16-byte aligned as the ABI requires at every call.
#include <cstdint>
#include <cstdio>

#include "assembler.hpp"
#include "memory_pages.hpp"

using namespace jit;

static int calls = 0;

extern "C" void say_hello(const char* name, std::int64_t n) {
    ++calls;
    std::printf("hello, %s (call %lld from JIT code)\n", name, static_cast<long long>(n));
}

int main() {
    Assembler a;
    // rsp mod 16 on entry is 8 (the caller's call pushed the return address).
    a.push(RBX);             // -> 0   rbx and r12 are callee-saved: we use them
    a.push(R12);             // -> 8   to keep values across our own calls, so
    a.sub_imm(RSP, 8);       // -> 0   we must restore them. Pad to stay aligned.
    a.mov(RBX, RDI);         // keep `name` across calls in a callee-saved register
    a.mov_imm(R12, 1);       // loop counter, also callee-saved
    auto loop = a.new_label();
    a.bind(loop);
    a.mov(RDI, RBX);
    a.mov(RSI, R12);
    a.mov_imm64(RAX, reinterpret_cast<std::uint64_t>(&say_hello));
    a.call(RAX);
    a.add_imm(R12, 1);
    a.cmp_imm(R12, 3);
    a.jcc(LE, loop);         // three calls
    a.add_imm(RSP, 8);
    a.pop(R12);
    a.pop(RBX);
    a.ret();

    MemoryPages pages(MemoryPages::page_size());
    pages.push(a.finish());
    pages.finalize();
    std::printf("code: %zu bytes in a %zu-byte page, now read+execute only\n", pages.size(), pages.capacity());

    auto greet = pages.entry<void (*)(const char*)>();
    greet("JIT");
    return calls == 3 ? 0 : 1;
}
