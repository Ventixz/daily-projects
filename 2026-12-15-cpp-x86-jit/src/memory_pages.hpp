// Executable memory for JIT code, kept W^X: pages are writable while code is
// being copied in, then flipped to read+execute. They are never both.
#pragma once
#include <cstddef>
#include <cstdint>
#include <stdexcept>
#include <vector>

namespace jit {

class MemoryPages {
public:
    // Reserve at least `bytes` bytes, rounded up to whole pages.
    explicit MemoryPages(std::size_t bytes);
    ~MemoryPages();
    MemoryPages(const MemoryPages&) = delete;
    MemoryPages& operator=(const MemoryPages&) = delete;
    MemoryPages(MemoryPages&& other) noexcept;
    MemoryPages& operator=(MemoryPages&& other) noexcept;

    // Append bytes. Throws if the pages are already executable or full.
    void push(const std::vector<std::uint8_t>& bytes);
    void push(const std::uint8_t* bytes, std::size_t n);

    // Make the pages read+execute (and no longer writable). Idempotent.
    void finalize();

    bool executable() const { return executable_; }
    std::size_t size() const { return used_; }
    std::size_t capacity() const { return capacity_; }
    const std::uint8_t* data() const { return mem_; }

    // The start of the code as a function pointer. Only once finalized:
    // calling into writable, non-executable memory would just crash.
    template <typename Fn>
    Fn entry(std::size_t offset = 0) const {
        if (!executable_) throw std::logic_error("MemoryPages: finalize() before calling the code");
        if (offset >= used_) throw std::out_of_range("MemoryPages: entry offset past the code");
        return reinterpret_cast<Fn>(const_cast<std::uint8_t*>(mem_) + offset);
    }

    static std::size_t page_size();

private:
    void release() noexcept;
    std::uint8_t* mem_ = nullptr;
    std::size_t capacity_ = 0;
    std::size_t used_ = 0;
    bool executable_ = false;
};

}  // namespace jit
