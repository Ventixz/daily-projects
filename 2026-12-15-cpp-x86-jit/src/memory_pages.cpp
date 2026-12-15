#include "memory_pages.hpp"

#include <sys/mman.h>
#include <unistd.h>

#include <cerrno>
#include <cstring>
#include <string>
#include <system_error>

namespace jit {

std::size_t MemoryPages::page_size() {
    static const std::size_t ps = static_cast<std::size_t>(sysconf(_SC_PAGESIZE));
    return ps;
}

MemoryPages::MemoryPages(std::size_t bytes) {
    if (bytes == 0) bytes = 1;
    const std::size_t ps = page_size();
    if (bytes > SIZE_MAX - ps) throw std::length_error("MemoryPages: size too large");
    capacity_ = (bytes + ps - 1) / ps * ps;
    void* p = mmap(nullptr, capacity_, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    if (p == MAP_FAILED) throw std::system_error(errno, std::generic_category(), "mmap");
    mem_ = static_cast<std::uint8_t*>(p);
}

MemoryPages::~MemoryPages() { release(); }

void MemoryPages::release() noexcept {
    if (mem_) munmap(mem_, capacity_);
    mem_ = nullptr;
    capacity_ = used_ = 0;
    executable_ = false;
}

MemoryPages::MemoryPages(MemoryPages&& o) noexcept
    : mem_(o.mem_), capacity_(o.capacity_), used_(o.used_), executable_(o.executable_) {
    o.mem_ = nullptr;
    o.capacity_ = o.used_ = 0;
    o.executable_ = false;
}

MemoryPages& MemoryPages::operator=(MemoryPages&& o) noexcept {
    if (this != &o) {
        release();
        mem_ = o.mem_;
        capacity_ = o.capacity_;
        used_ = o.used_;
        executable_ = o.executable_;
        o.mem_ = nullptr;
        o.capacity_ = o.used_ = 0;
        o.executable_ = false;
    }
    return *this;
}

void MemoryPages::push(const std::vector<std::uint8_t>& bytes) { push(bytes.data(), bytes.size()); }

void MemoryPages::push(const std::uint8_t* bytes, std::size_t n) {
    if (!mem_) throw std::logic_error("MemoryPages: moved-from");
    if (executable_) throw std::logic_error("MemoryPages: pages are executable, no more writes");
    if (n > capacity_ - used_)
        throw std::length_error("MemoryPages: " + std::to_string(n) + " bytes do not fit (" +
                                std::to_string(capacity_ - used_) + " left)");
    if (n) std::memcpy(mem_ + used_, bytes, n);
    used_ += n;
}

void MemoryPages::finalize() {
    if (!mem_) throw std::logic_error("MemoryPages: moved-from");
    if (executable_) return;
    if (mprotect(mem_, capacity_, PROT_READ | PROT_EXEC) != 0)
        throw std::system_error(errno, std::generic_category(), "mprotect");
    // x86 keeps instruction and data caches coherent, so no explicit flush is
    // needed here; __builtin___clear_cache is a no-op on x86-64 anyway.
    __builtin___clear_cache(reinterpret_cast<char*>(mem_), reinterpret_cast<char*>(mem_ + used_));
    executable_ = true;
}

}  // namespace jit
