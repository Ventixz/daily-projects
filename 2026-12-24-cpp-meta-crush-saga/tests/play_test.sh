#!/usr/bin/env bash
# Plays the game through real compilers and compares it with the ordinary program.
set -uo pipefail
cd "$(dirname "$0")/.."
tmp=$(mktemp -d "$PWD/build/play.XXXXXX")
trap 'rm -rf "$tmp"' EXIT
pass=0 fail=0
ok() { if "${@:2}"; then pass=$((pass + 1)); else fail=$((fail + 1)); echo "FAILED: $1"; fi; }
refused() { ! "$@" >/dev/null 2>&1; }

# Finds a move with '?', then steers to it: "?" marks two gems with <>.
driver=build/driver
compilers=()
for c in g++ clang++; do command -v $c >/dev/null && compilers+=("$c"); done

keys_for() {  # a long game: seed -> keys, using the hint for every move
    python3 - "$1" "$2" <<'PY'
import re, subprocess, sys
seed, moves = sys.argv[1], int(sys.argv[2])
keys, pos = '', 36
for _ in range(moves):
    out = subprocess.run(['build/driver', seed, keys + '?'], capture_output=True, text=True, check=True).stdout
    frame = out.split('META CRUSH SAGA')[-1]
    rows = [l[2:] for l in frame.split('\n') if re.match(r'  ([ \[<][A-F][ \]>]){8}$', l)]
    assert len(rows) == 8, frame
    picked = [r * 8 + c for r in range(8) for c in range(8) if rows[r][3 * c] == '<']
    if len(picked) != 2: break
    a, b = picked
    pos = int(re.search(r'^cursor (\d+)$', out, re.M).group(1))
    dy, dx = a // 8 - pos // 8, a % 8 - pos % 8
    keys += '?' + ('s' * dy if dy > 0 else 'w' * -dy) + ('d' * dx if dx > 0 else 'a' * -dx)
    keys += ' ' + ('d' if b == a + 1 else 's')
print(keys, end='')
PY
}

for cxx in "${compilers[@]}"; do
    for seed in 7 4294967295; do
        keys="$(keys_for $seed 6) zn?"
        $driver $seed "$keys" >"$tmp/want"
        { CXX=$cxx ./play --plain --save "$tmp/s" --seed $seed --keys "$keys" && cat "$tmp/s/state.txt"; } >"$tmp/got"
        ok "$cxx, seed $seed: ${#keys} turns match the ordinary program" cmp "$tmp/want" "$tmp/got"
        ok "the game had matches in it" grep -q '\*' "$tmp/got"
    done
    ok "$cxx: no temporary files left" test "$(ls -A "$tmp/s")" = state.txt

    # A saved game continues where it stopped, whichever compiler is used next.
    CXX=$cxx ./play --plain --save "$tmp/s" --seed 5 --keys 'wwa' >/dev/null
    CXX=g++ ./play --plain --save "$tmp/s" --keys ' d' >/dev/null
    $driver 5 'wwa d' | tail -n 16 | grep -A99 '^crush 1' >"$tmp/want"
    ok "$cxx: continue a saved game" cmp "$tmp/want" "$tmp/s/state.txt"

    # The compiler did all of it: the object has no code at all, and the program that prints
    # the constants agrees with the bytes in the object file.
    deep=(); [[ $cxx == clang++ ]] && deep=(-fconstexpr-steps=200000000)
    $cxx -std=c++17 "${deep[@]}" -DCRUSH_SEED=7u -c src/turn.cpp -o "$tmp/t.o"
    ok "$cxx: no machine code" test "$(size -A "$tmp/t.o" | awk '$1==".text"{print $2}')" = 0
    ok "$cxx: no undefined symbols" test -z "$(nm -u "$tmp/t.o")"
    objcopy -O binary --only-section=.crush.frames "$tmp/t.o" "$tmp/frames"
    $cxx -std=c++17 "${deep[@]}" -DCRUSH_SEED=7u -DCRUSH_MAIN src/turn.cpp -o "$tmp/turn"
    "$tmp/turn" >"$tmp/printed"
    ok "$cxx: running it prints the same" cmp "$tmp/frames" "$tmp/printed"
    ok "$cxx: colours are on by default" grep -q $'\e\[1;38;5;16;48;5;' "$tmp/frames"

    # Undefined behaviour in a constant expression is an error, not a surprise.
    for bad in 'start_game(1).state.board.gem[64]' '2147483647 + start_game(1).state.level' \
               'save_too_small()' '1 << (31 + start_game(1).state.level)'; do
        cat >"$tmp/bad.cpp" <<EOF
#include "../../src/text.hpp"
using namespace crush;
constexpr int save_too_small() { Text<10> t; write_state(t, start_game(1).state); return t.size; }
constexpr int x = static_cast<int>($bad);
EOF
        ok "$cxx rejects $bad" refused $cxx -std=c++17 "${deep[@]}" -c "$tmp/bad.cpp" -o "$tmp/bad.o"
        [[ $bad == save_too_small* ]] && ok "$cxx names the full buffer" \
            grep -q text_buffer_overflow <($cxx -std=c++17 "${deep[@]}" -c "$tmp/bad.cpp" -o "$tmp/bad.o" 2>&1)
    done
done

# Damaged save files: one clear message, and the file is left alone.
damaged() {  # name, sed script, expected message
    ./play --plain --save "$tmp/d" --seed 1 --keys '' >/dev/null
    sed -i "$2" "$tmp/d/state.txt"; cp "$tmp/d/state.txt" "$tmp/before"
    for cxx in "${compilers[@]}"; do
        CXX=$cxx ./play --plain --save "$tmp/d" --keys ' ' >/dev/null 2>"$tmp/err"
        ok "$1 ($cxx): exit status" test $? = 1
        ok "$1 ($cxx): message, got: $(cat "$tmp/err")" grep -q "$3" "$tmp/err"
        ok "$1 ($cxx): file untouched" cmp "$tmp/before" "$tmp/d/state.txt"
    done
}
damaged 'unknown gem' '$s/^./Z/' 'unknown gem'
damaged 'too many moves' 's/^moves .*/moves 99/' 'number out of range'
damaged 'extra text' '$aA' 'extra text'
damaged 'code injection' '$a)crush"; int injected; //' 'unexpected character'
damaged 'finished level' 's/^score .*/score 5000/' 'already finished'
damaged 'empty file' 'd' 'expected format'

# Odd places and odd arguments.
odd="$tmp/a \"b\" \$c 'd'"
ok 'a save folder with quotes in its name' ./play --plain --save "$odd" --seed 1 --keys 'w ' >/dev/null
for seed in 4294967296 -1 01 '1;x' 99999999999999999999; do
    ok "seed $seed is refused" refused ./play --save "$tmp/x" --seed "$seed" --keys ''
done

# The interactive loop, on a pseudo-terminal: arrows, Enter, ignored keys, quit.
python3 - "$tmp/tty" >"$tmp/screen" <<'PY'
import os, pty, sys, time, select
pid, fd = pty.fork()
if pid == 0:
    os.environ['TERM'] = 'xterm'
    os.execv('./play', ['./play', '--plain', '--save', sys.argv[1], '--seed', '7'])
seen = b''
def wait(quiet=0.6):
    global seen
    while select.select([fd], [], [], quiet)[0]:
        try: data = os.read(fd, 65536)
        except OSError: return
        if not data: return
        seen += data
wait(1.5)
for key in (b'\x1b[A', b'\x1b[C', b'x', b'\x1bOB', b'\r'):
    os.write(fd, key); wait()
os.write(fd, b'q'); wait()
sys.stdout.buffer.write(seen)
sys.exit(os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]))
PY
ok 'interactive: exit status' test $? = 0
$driver 7 'wds ' | grep -A99 '^crush 1' >"$tmp/want"
ok 'interactive: arrows and Enter' cmp "$tmp/want" "$tmp/tty/state.txt"
ok 'interactive: turn time shown' grep -q 'compiled in [0-9]* ms' "$tmp/screen"
ok 'interactive: cursor restored' grep -q $'\e\[?25h' "$tmp/screen"

echo "$pass play checks passed, $fail failed (compilers: ${compilers[*]})"
((fail == 0))
