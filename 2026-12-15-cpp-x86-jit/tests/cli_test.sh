#!/bin/sh
# End-to-end checks of the three programs.
set -u
cd "$(dirname "$0")/.."
fail=0
check() { # name expected actual
    if [ "$2" = "$3" ]; then echo "  ok   $1"; else echo "  FAIL $1: expected [$2] got [$3]"; fail=1; fi
}
check "hello_jit default"   "Hello, World!"  "$(./build/hello_jit 2>/dev/null)"
check "hello_jit message"   "jit says hi"    "$(./build/hello_jit 'jit says hi' 2>/dev/null)"
check "callback_jit"        "3"              "$(./build/callback_jit | grep -c 'from JIT code')"
check "calc basic"          "31"             "$(./build/calc 'x*x + 3*y' 4 5)"
check "calc builtins"       "8"              "$(./build/calc 'max(a, b) - 1' 7 9)"
check "calc pow wraps"      "0"              "$(./build/calc 'pow(2, 64)')"
check "calc no vars"        "-3"             "$(./build/calc '-7 / 2')"
check "calc dump ends ret"  "c3"             "$(./build/calc --dump '1' | head -n -1 | tr ' ' '\n' | tail -n 1)"
./build/calc 'x +' 1 >/dev/null 2>&1;   check "calc parse error exit" "1" "$?"
./build/calc 'x + y' 1 >/dev/null 2>&1; check "calc arg count exit"   "2" "$?"
./build/calc 'x' 1.5 >/dev/null 2>&1;   check "calc bad number exit"  "1" "$?"
exit $fail
