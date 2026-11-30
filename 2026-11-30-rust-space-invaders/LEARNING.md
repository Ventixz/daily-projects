# Learning: Space Invaders from Scratch, in Rust (Starfall, an invader-style shooter)

**Source:** "Space Invaders from Scratch", Parts 1–5, by Nick Tasios
(<http://nicktasios.nl/posts/space-invaders-from-scratch-part-1.html>). It is listed in the C/C++
section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
nicktasios.nl could not be reached from the build environment, so this project follows the
series' **outline**, not its text or code: a CPU-side framebuffer at the arcade's 224×256
resolution, 1-bit sprites with blitting and pixel-perfect collision, a fixed-timestep game loop
with input, an animated marching alien formation with bullets, and a score drawn with a bitmap
font. The tutorial uses C++ with GLFW and OpenGL. This version is Rust with **only the standard
library**. It shows the framebuffer in a terminal with 24-bit colour, or saves it as an image.

The game is an original take on the genre. It has its own name, its own sprites (jellies,
beetles, pods and a winged ship), its own colours and its own tuning. It does not copy the
arcade game's art.

> Written by the daily-project routine (Claude), not by the repo owner.

![Starfall, 11.7 seconds into a demo run](docs/screenshot.png)

(That's a real frame: `starfall demo --seed 3 --frames 700 --out shot.ppm`, converted to PNG.)

## What it is

- **Play** (`starfall`): runs in your terminal at 60 updates per second and redraws 30 times a
  second. Each character cell shows two pixels by using `▀` with separate foreground and
  background colours. The view shrinks 1×–4× to fit the terminal.
- **Demo** (`starfall demo`): a built-in autopilot plays a seeded game headlessly as fast as it
  can, prints a summary and can save the last frame as a PPM image. The same seed always gives
  the same game, down to the pixel.

Rules: 55 aliens in 5 rows march sideways together. When they hit a wall they drop a row and turn
around, and they speed up as their numbers fall. You get one shot on screen at a time. Only the
bottom alien in a column can fire. Shots that meet head-on destroy each other. You have 3 lives.
If the aliens reach your line, the game ends immediately. Each new wave starts a row lower than
the last one (up to 4 rows lower). Points: jelly 30, beetle 20, pod 10.

## Run it

You need Rust 1.87 or newer. There are no crates to download.

**Windows 11 (PowerShell):**

```powershell
winget install Rustlang.Rustup
rustup default stable
cargo --version
cd 2026-11-30-rust-space-invaders
cargo run --release              # play in Windows Terminal (shrink the font if it says the window is too small)
cargo run --release -- demo --seed 3 --frames 700 --out shot.ppm
cargo test --release
```

**Linux / macOS / WSL:** the same `cargo` commands work.

Controls: **← →** or **A D** to move, **Space** or **W** to fire, **P** to pause, **R** to restart
after game over, **Q** or **Ctrl-C** to quit. `--seed N` replays a particular game, and
`--scale 1..4` forces a zoom level.

> Play mode was tested on Linux in a real pseudo-terminal: keys, firing, pause, quitting and
> putting the terminal back afterwards. The Windows console code compiles and passes clippy for
> `x86_64-pc-windows-gnu`, but it has **not** been run on a Windows machine. If it misbehaves in
> Windows Terminal, `demo` mode works the same everywhere.

## What this project teaches

### 1. A framebuffer is just an array, and "drawing" is copying bits into it

`Buffer` is a `Vec<u32>` of `0xRRGGBB` pixels. `Sprite` is a 1-bit mask built from ASCII art
(`"..#####.."`). `draw_sprite` loops over the mask and writes lit pixels, skipping any that fall
outside the buffer. That one check is all the clipping you need. Everything on screen is drawn
this way, the HUD text included (`font.rs`, hand-made 5×7 glyphs). Because the renderer is a pure
function `Game → Buffer`, the same frame can go to a terminal, a PPM file or a test assertion.

### 2. Pixel-perfect collision is a bounding-box test plus a scan of the overlap

`buffer::overlap` first works out where the two rectangles intersect. If they don't, it returns
false straight away, which is what happens for almost every pair. Otherwise it scans only the
overlapping area for a pixel lit in **both** masks. A test checks that a shot passing through the
gap between two alien columns doesn't count as a hit, even though it's inside their combined
bounding box. A bounding-box-only check would get that wrong.

### 3. A fixed timestep makes the game deterministic and testable

`Game::step(Input)` advances the world exactly one tick. It never reads the clock or the keyboard.
The play loop decides when to call it (every 1/60 s, sleeping until the next deadline, and not
trying to catch up after a stall). Tests and the demo just call it in a tight loop. Together with
a seeded xorshift PRNG for alien fire, this lets `same_seed_same_game` compare 3000-tick runs
event for event, and lets the e2e test check that two demo runs give byte-identical images.

### 4. Move the formation as one block, not 55 separate aliens

Aliens store only `(row, col, kind, state)`. Their screen position is `formation origin + cell
offset`. On each step the code takes the left and right edges of the **surviving** aliens only. If
the next sideways step would cross a wall, the formation drops and turns around instead. That's
why clearing out the side columns lets the block travel further. The step interval is
`1 + alive × 23 / 55` ticks: 24 ticks with all 55 alive, down to 1 tick with one left. That gives
the classic speed-up without any special cases.

### 5. Small state machines beat booleans

Each alien is `Alive | Dying(ticks) | Dead`, so it can show the burst sprite for 12 ticks and
can't be hit while it does. The game is `Playing | PlayerWrecked(t) | WaveCleared(t) | GameOver`.
The aliens freeze while your wreck is on screen, and the next wave starts after a pause. `step`
also returns a list of `Event`s (`AlienKilled`, `PlayerHit`, `Invaded`, …). The tests assert on
these instead of digging through game state.

### 6. Terminals only tell you when a key goes down

There is no key-up event in a terminal. Holding a key sends one press, then a pause of about
500 ms, then repeats every ~30 ms. `term::Held` treats a key as held for 520 ms after the first
press, which covers the pause, and for 90 ms after each repeat, so letting go stops the ship
quickly. Pressing the opposite direction cancels the old one at once. Arrow keys arrive as
escape sequences (`ESC [ D`), which `KeyParser` decodes byte by byte. On Unix, `stty` switches off
line buffering, echo and signals, so Ctrl-C reaches the game as byte 3 and the game can restore
the terminal before it exits. On Windows, a few `kernel32` calls declared by hand
(`SetConsoleMode` with virtual-terminal input and output) give the same byte stream. The restore
code lives in a `Drop` guard, so it runs even if the game panics.

### 7. Don't redraw what hasn't changed

A frame is about 7,000 cells (or 28,000 at full size). Sending a 24-bit colour code for every
cell would mean writing megabytes a second. `frame_to_ansi` sends a colour code only when the
colour changes from the previous cell. A space with the right background stands in for any cell
whose two pixels match. An average frame comes to about 16 KB. When shrinking the view it keeps
any lit pixel in each block, so 1-pixel shots don't disappear.

## Tests (40: 37 unit + 3 end-to-end, about 0.1 s)

```
cargo test --release
```

- **buffer / font / sprites:** clipping at all four edges, transparency, pixel-perfect versus
  bounding-box overlap, every glyph is 5×7 and different from the others, and both animation
  frames of each alien are the same size.
- **game:** the ship stops at the walls; one shot at a time; a hit kills the right alien and
  scores; a shot through the gap misses; the formation marches, drops and turns around; it speeds
  up as aliens die; wall detection ignores dead columns; reaching your line ends the game; getting
  hit and respawning; the last life ends the game; shots collide head-on; a new wave starts lower;
  only bottom aliens fire, and never more than the cap; same seed gives the same game.
- **render:** every alien pixel is drawn in its kind's colour; the pause and game-over overlays.
- **term:** arrow and letter decoding (including `ESC [ 1;5C`), the held-key timing, colour codes
  sent only on change, shrinking keeps thin lines, choosing the zoom level.
- **autopilot:** dodges an incoming shot, and clears a wave in a real game.
- **cli (real binary):** valid PPM of the right size, deterministic output, the autopilot scores
  ≥ 990 in 100 s, and bad arguments exit with code 2 and print usage.

Also checked by hand: `cargo clippy --all-targets` is clean on Linux and for the Windows target.

## Layout

```
2026-11-30-rust-space-invaders/
├── Cargo.toml          # no dependencies
├── src/
│   ├── main.rs         # CLI: play loop (60 Hz update / 30 Hz draw) and headless demo
│   ├── game.rs         # rules, formation march, shots, phases, events + most tests
│   ├── buffer.rs       # framebuffer, 1-bit sprites, pixel-perfect overlap
│   ├── sprites.rs      # original pixel art
│   ├── font.rs         # 5x7 bitmap font
│   ├── render.rs       # Game -> Buffer
│   ├── term.rs         # ANSI half-block output, key parsing, held keys, stty / Win32 console
│   ├── ppm.rs          # P6 image writer
│   ├── autopilot.rs    # the demo bot
│   └── rng.rs          # xorshift64* PRNG
├── tests/cli.rs        # end-to-end tests against the built binary
└── docs/screenshot.png
```

## Where it differs from the tutorial

- **Rust and a terminal instead of C++, GLFW and OpenGL.** The tutorial uploads its CPU buffer to
  a GPU texture every frame. Here the same buffer goes to the terminal or to a PPM file. The
  framebuffer, sprites, game loop, animation, collision and score text all work the same way.
- **Original art and name.** The game mechanics follow the genre, but none of the arcade game's
  look is reused.
- **Extras** that the series doesn't cover: alien shots, lives and respawning, waves that start
  lower each time, shots colliding head-on, a seeded replay mode, an autopilot, and tests.
- **No shields (bunkers) and no bonus saucer.** See below.

## Ideas for next steps

- Destructible shields: give each shield its own 1-bit mask and clear pixels around where a shot
  hits. `overlap` already finds the exact pixel.
- A bonus saucer that crosses the top now and then, worth a random score.
- Sound with the terminal bell on `Event::AlienKilled`, or a real audio crate.
- A GPU window with `minifb` or `pixels`: the `Buffer` can be passed in as-is.

## License

Licensed under the MIT License; see the LICENSE file at the repository root. The structure follows
"Space Invaders from Scratch" by Nick Tasios
(<http://nicktasios.nl/posts/space-invaders-from-scratch-part-1.html>); no text or code from it
is copied here.
