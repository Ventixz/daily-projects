// Part 1: put machine code in memory and run it.
// The generated function makes the write(2) system call itself, with no libc,
// and returns what the kernel returned (the byte count, or -errno).
#include <cstdio>
#include <cstring>
#include <string>

#include "assembler.hpp"
#include "memory_pages.hpp"

using namespace jit;

int main(int argc, char** argv) {
    std::string msg = argc > 1 ? std::string(argv[1]) + "\n" : "Hello, World!\n";

    Assembler a;
    auto text = a.new_label();
    a.mov_imm(RAX, 1);                                         // syscall number: write
    a.mov_imm(RDI, 1);                                         // fd: stdout
    a.lea_rip(RSI, text);                                      // buf: the bytes after ret
    a.mov_imm(RDX, static_cast<std::int64_t>(msg.size()));     // count
    a.syscall();                                               // rax = result; clobbers rcx, r11
    a.ret();
    a.bind(text);
    a.bytes(msg.data(), msg.size());
    std::vector<std::uint8_t> code = a.finish();

    MemoryPages pages(code.size());
    pages.push(code);
    pages.finalize();  // writable -> executable

    std::fflush(stdout);  // our write bypasses stdio's buffer
    long written = pages.entry<long (*)()>()();
    std::fprintf(stderr, "[%zu bytes of code+data, write returned %ld]\n", code.size(), written);
    return written == static_cast<long>(msg.size()) ? 0 : 1;
}
