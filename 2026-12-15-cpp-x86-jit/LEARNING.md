# Learning: a minimal x86-64 JIT compiler in C++

**Source:** "Writing a minimal x86-64 JIT compiler in C++", Parts 1 and 2, by Paul Silisteanu
(solarianprogrammer.com), listed under C/C++ in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial's site couldn't be reached from the build environment (the proxy refused the host). So this
project follows the tutorial's well-known arc: Part 1 puts machine code in memory from `mmap` and runs it
to print "Hello, World!" with a raw `write` system call. Part 2 wraps that memory in a class, makes it
W^X, and has the generated code call back into a C++ function. It doesn't follow the tutorial's text or
code. Everything here was written from scratch in C++17 with only the standard library and POSIX.

One change from the tutorial: it writes the instruction bytes out by hand. This project builds a small
**assembler** (an x86-64 encoder) instead, and puts a third step on top: a **compiler for integer
expressions** that turns `max(a, b) * 2 - c / 3` into a native function.

> Written by the daily-project routine (Claude), not by the repo owner.

## What's here

| Program | What it shows |
|---|---|
| `build/hello_jit [msg]` | Part 1. About 30 bytes of generated code make the `write(1, msg, len)` system call themselves (no libc) and return what the kernel returned. The message bytes sit right after `ret`, and `lea msg(%rip)` finds them. |
| `build/callback_jit` | Part 2. Generated code calls a C++ function three times in a loop. It passes a pointer and a counter, keeps them in callee-saved registers across the calls, and keeps the stack aligned. |
| `build/calc [--dump] EXPR VALUES...` | The extension. It compiles an expression to machine code and runs it. `--dump` prints the code's bytes in hex. |

```sh
make test                 # builds everything, runs 957 checks + 11 end-to-end CLI checks
make sanitize             # the same under AddressSanitizer + UndefinedBehaviorSanitizer

./build/hello_jit
./build/calc 'x*x + 3*y' 4 5             # 31
./build/calc 'max(a, b) - 1' 7 9         # 8  (abs, max, min and pow are C++ functions it calls)
./build/calc --dump 'x / y' 1 1          # the bytes, then 1
```

You need Linux on x86-64, g++ (or clang++) and make. To compare the assembler's output with GNU `as`,
the tests also need binutils (`as` and `objcopy`). Without them that one test is skipped.

## Layout

```
src/memory_pages.{hpp,cpp}  mmap'd pages: writable while code is copied in, then read+execute (W^X)
src/assembler.{hpp,cpp}     x86-64 encoder: REX/ModRM/SIB, imm forms, labels with rel32 fixups
src/expr.{hpp,cpp}          parser -> tree -> interpreter (reference) and code generator (JIT)
src/hello_jit.cpp           Part 1
src/callback_jit.cpp        Part 2
src/calc.cpp                command-line front end
tests/tests.cpp             unit, differential and fuzz tests
tests/cli_test.sh           end-to-end checks of the three programs
```

## What I learned

### 1. Running bytes as code takes two system calls

`mmap(PROT_READ|PROT_WRITE)` gives you pages. You copy the bytes in, then `mprotect(PROT_READ|PROT_EXEC)`.
After that you can cast the address to a function pointer and call it. The CPU doesn't care that a
compiler didn't make the bytes.

The pages are never writable and executable at the same time (**W^X**). The tutorial's Part 1 maps them
RWX for simplicity. That works on most Linux systems, but it's the classic way for a memory-corruption
bug to become code execution, and hardened systems (SELinux `execmem`, macOS, OpenBSD) refuse it. The
tests prove the kernel enforces both halves. They work in a forked child: writing to finalized pages
gets SIGSEGV, and calling into pages that are still writable also gets SIGSEGV. On x86 you don't need to
flush the instruction cache after writing code, because the hardware keeps it coherent. ARM does need a
flush. `__builtin___clear_cache` is there so the intent is visible.

`MemoryPages::entry<Fn>()` won't hand out a function pointer until the pages are finalized. Before that,
calling the pointer is guaranteed to crash, so returning it would only be a trap.

### 2. x86-64 encoding is a few rules applied very carefully

Almost every instruction here is `[REX] opcode ModRM [SIB] [disp] [imm]`:

- **REX** (`0100WRXB`). W picks 64-bit operands. R, X and B each give one more bit to a register field,
  which is how r8–r15 are reached. A REX byte with no bits set is normally left out, but it is *required*
  to address `spl/bpl/sil/dil` as bytes. Without it, those same encodings mean `ah/ch/dh/bh`. `setcc`
  and `movzx` get this wrong silently if you forget.
- **ModRM** gives the mode (register, `[base]`, `[base+disp8]`, `[base+disp32]`) and two 3-bit register
  fields. Two encodings are taken:
  - rm=`100` (rsp/r12) means a **SIB byte follows**. So `[rsp+8]` needs an extra `0x24`.
  - mod=`00` with rm=`101` (rbp/r13) means **RIP-relative** (and plain disp32 in 32-bit code). So
    `[rbp]` must be written as `[rbp+0]` with a disp8. That's why every stack-slot access off rbp has a
    displacement byte.
- **Immediates**: `83 /n ib` takes a sign-extended byte and `81 /n id` takes 4 bytes. `rax` has its own
  shorter `05/2D/3D id` forms, and GNU as uses them, so this encoder does too. `mov` with an immediate
  has `C7 /0 id` (sign-extended 32-bit, 7 bytes) and `B8+r io` (`movabs`, a full 64 bits, 10 bytes).
- **Relative jumps** count from the *end* of the instruction. Labels can be used before they're bound:
  each use records where its rel32 field is, and `finish()` patches them all in.

**How the encoder is checked.** Writing encodings by hand is exactly where off-by-one-bit mistakes hide.
So the test builds 8,181 instruction forms: every register pair for each ALU op, every base register ×
9 displacements for loads and stores, all 16 condition codes × 16 byte registers for `setcc`, and so
on. It emits each one with this assembler and also writes the same instruction as AT&T text. It runs the
text through **GNU as** and `objcopy`, then compares the bytes: all 43,347 match. If anything differs,
it re-runs case by case and prints the first instructions that disagree.

### 3. Calling C++ from generated code is all about the ABI

- **No rel32 calls.** `call rel32` can only reach ±2 GB, and the JIT pages and the C++ function can be
  much further apart than that. So the address goes in a register: `movabs $fn, %rax; call *%rax`.
- **Argument registers.** `rdi, rsi, rdx, rcx, r8, r9` carry the arguments, in that order, and `rax`
  carries the result. The generated function copies its own arguments into stack slots
  (`[rbp-8]`, `[rbp-16]`, …) in the prologue, because calling anything may overwrite those registers.
- **Caller-saved vs callee-saved.** The C++ callee may change rax, rcx, rdx, rsi, rdi and r8–r11.
  `callback_jit` keeps its pointer and counter in rbx and r12 instead. Those registers survive the call,
  but it has to save them itself and restore them before it returns.
- **16-byte stack alignment at every `call`.** This is the one that bites. At entry, rsp is 8 mod 16
  (the return address was just pushed), and every push flips it. A misaligned call usually *works*,
  until the callee uses an aligned SSE instruction (`movaps`) on a stack slot and crashes somewhere far
  from the cause. The expression compiler counts its own pushes, so it knows the alignment at each call
  site when it generates the code. It adds `sub $8, %rsp` only when the count is odd.

  The test for this calls a 2-line assembly function that returns its own rsp. It checks that the value
  is 8 mod 16 from 63 call sites: every frame size (0–6 parameters), push depths 0–7, and with other
  arguments waiting on the stack. Removing the padding makes it fail.

### 4. The expression compiler: a stack machine on the real stack

The grammar has `+ - * / %`, unary minus, comparisons giving 0/1, parentheses, up to 6 named parameters
and calls to registered C++ functions with up to 6 arguments. Code generation is the simplest scheme that
is still real native code:

- Each node leaves its value in `rax`.
- A binary node computes the left side, `push %rax`, computes the right side, `mov %rax,%rcx`,
  `pop %rax`, then does `op %rcx,%rax`.
- A call pushes each argument as it's computed, then pops them into `r9…rdi` in reverse order.

It doesn't allocate registers or optimize. The point is to get every byte right, not to be fast.

**Semantics with no undefined behaviour.** The values are int64 and arithmetic wraps (two's complement),
which is just what `add` and `imul` do. Division needed real decisions, because `idiv` **traps (SIGFPE)**
in two cases: a zero divisor, and `INT64_MIN / -1`, whose quotient doesn't fit. The generated code checks
for both before it reaches `idiv`:

| | result |
|---|---|
| `a / 0` | `0` |
| `a % 0` | `a` |
| `INT64_MIN / -1` | `INT64_MIN` (wraps, done with `neg`) |
| `a % -1` | `0` |

These keep `a == (a / b) * b + a % b` true for *every* pair. A test checks that across all pairs of 13
edge values. Division truncates toward zero, like C and like `idiv`. `-9223372036854775808` is read as a
literal, because the positive value it would otherwise negate doesn't fit in an int64.

**Hostile input.** The parser, code generator, interpreter and tree destructor all recurse. So nesting
is capped (about 100 levels of parentheses) and so is the total node count (20,000). Past either limit
you get a `ParseError`, not a stack overflow. That holds for 100,000 open parentheses and for 100,000
minus signs in a row.

### 5. Testing a JIT: keep a slow version that's obviously right

`interpret()` walks the same tree with plain C++ arithmetic (using unsigned math so it wraps the same
way). Every expression in the tests runs both ways and must agree. Beyond the hand-written cases:

- **Differential test:** 1,500 random expressions with 0–6 parameters, nesting up to 6, every operator
  and nested calls, each run on 20 random argument sets biased toward `0, ±1, INT64_MIN, INT64_MAX`.
  That's 30,000 evaluations where the JIT and the interpreter agree.
- **Parser fuzz:** 20,000 random strings over the grammar's alphabet. Each one either compiles and
  agrees with the interpreter, or is rejected with a `ParseError`. None crashes.
- **Deliberate breakages:** I broke the code 7 ways, one at a time: dropped the alignment pad, removed
  the `-1` check before `idiv`, popped call arguments in the wrong order, used unsigned `<`, dropped the
  SIB byte for rsp/r12, used mod=00 for `[rbp]`, and lost the remainder. Every one was caught, either as
  failed checks or as the SIGFPE crash.
- **Sanitizers:** `make sanitize` runs it all under ASan + UBSan. That found real UB in the *tests'* own
  helper functions: signed overflow in plain `int64` addition when the random tests fed them extreme
  values. It also showed that ASan catches SIGSEGV and turns it into `exit(1)`. The W^X tests now restore
  `SIG_DFL` in the forked child, so the child dies of the real signal.

## Things I'd do next

- Register allocation, even simple "keep the top of the stack in a register", to cut the push/pop traffic.
- Constant folding, and strength reduction for `* 2^k` and `/ 2^k`.
- Short `jmp rel8` forms with relaxation (GNU as does this; here every jump is rel32).
- An `if`/ternary and `let` bindings, which would need real control flow in the code generator.
- An AArch64 back end, which would also make the instruction-cache flush matter.
