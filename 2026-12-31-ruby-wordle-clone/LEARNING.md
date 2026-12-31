# Learning: a Wordle clone for the terminal, with a solver

**Source:** "Wordle Clone", a video tutorial ([youtu.be/_W0RN_Cqhpg](https://youtu.be/_W0RN_Cqhpg)) listed under
Dart/Flutter in [practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The video wasn't watched and the build machine has no Dart, so this builds what the title asks for in Ruby,
and doesn't follow the tutorial's code.

It uses only Ruby's standard library. The solver and the "evil" host are additions.

> Written by the daily-project routine (Claude), not by the repo owner.

<img src="example/screen.png" width="720" alt="Two finished guesses and a half-typed third, in normal and in high-contrast colours">

*Drawn in a browser from the program's own output. Both panels show the same game.*

## Running it

Needs Ruby 3.2 or newer (built on 3.3) and a Unix-like terminal.

```sh
bin/five                      # today's puzzle
bin/five practice             # a random word, as often as you like
bin/five evil                 # no word is picked, and the replies dodge you
bin/five review               # how good today's guesses were
bin/five share                # today's squares, to paste somewhere
bin/five stats                # wins and streaks
bin/five helper crane=.y..g   # help with a puzzle you're playing elsewhere
ruby test/run.rb              # 51 tests, about 10 s
```

Add `--hard` for hard mode, or `--contrast` for blue and orange. While playing, `?` gives a hint, and hints show up
in what you share. Games are saved in `~/.local/state/five/games.json`.

## Layout

```
lib/five/score.rb      two words -> coloured squares
lib/five/words.rb      word lists, and which word belongs to which day
lib/five/game.rb       turns, winning, refused words, hard mode
lib/five/evil.rb       the host that never picks a word
lib/five/solver.rb     finds the guess that tells you most
lib/five/review.rb     goes back over a finished game
lib/five/store.rb      the save file
lib/five/stats.rb      totals and streaks
lib/five/view.rb       game -> text
lib/five/terminal.rb   key presses, full-screen mode
lib/five/cli.rb        commands
tools/                 builds the word lists, ranks first words, runs the benchmark
```

The first eight know nothing about the screen, so most tests need no terminal.

## What I learned

### 1. Colouring needs two passes

"Yellow if the letter is in the word" is wrong when letters repeat. Guess GEESE when the answer is EJECT, which
has two Es:

| G | E | E | S | E |
|---|---|---|---|---|
| grey | yellow | **green** | grey | grey |

The green takes one E, the first yellow takes the other, and nothing is left for the last. So greens go first
and use up letters, then yellows take what's left, from left to right.

### 2. A reply is a number

Five squares with three colours make 3⁵ = 243 possible replies. Packed into one number, a reply can be compared in
one step or used as an array index. The solver leans on both.

### 3. A good guess splits the list

For each guess, sort all possible answers by the reply they would give. Whatever the real answer is, you end up
in one of those groups. So the best guess makes many small groups, even if it can't be the answer itself.

Say MATCH comes back `.gggg`. BATCH, CATCH, HATCH, LATCH, PATCH and WATCH all fit, and trying them one by one can
lose the game. The solver plays BAWLS: it can't win, but B, W and L each point to one word, and only CATCH, HATCH and
PATCH stay together.

### 4. Share work between guesses

Ranking every first word takes 6,510 guesses × 1,950 answers, about 12.7 million scores. Done plainly that is
about 36 seconds here.

What one letter adds to the score depends on where it stands in the guess and on the answer, but not on the other
letters. "E in squares 3 and 5" can be worked out once for all answers, and every guess with E in just those
squares reuses it. A score is then a sum of at most five looked-up numbers, and the same ranking takes about 3 seconds.

### 5. An evil host needs no lies

The evil host keeps a list, not a word. For each guess it gives the reply that leaves the most words possible.
It never contradicts itself, and you win once it has only one word left. It's the solver's grouping, used against you.

### 6. Hard mode isn't "guess a possible answer"

The rule is only that hints must be used: greens stay, and yellow letters appear somewhere. You may even put a
yellow letter back in the square where it was just wrong. Letters are counted, so two hinted Es mean two Es.

Hard mode is also harder for the solver, because it can't play the odd word from section 3:

| First word | Average guesses | Lost |
|---|---|---|
| CRATE | 3.373 | 0 of 1,950 |
| CRATE, hard mode | 3.469 | 4 |
| RAISE | 3.425 | 0 |
| RAISE, hard mode | 3.529 | 8 |

These numbers are for this word list, not the original game's. `ruby tools/benchmark.rb` repeats them.

### 7. "Random, but the same for everyone"

Every player needs the same word on the same day, without a server. A seeded shuffle could change with the Ruby
version, so the words are sorted by their SHA-256 hash instead. That order looks random, is the same everywhere,
and uses every word once before any repeats.

### 8. Save facts, work out the rest

The save file has the guesses and, once a game is over, the answer. Colours, wins and streaks are worked out from those,
so there's no counter that can go wrong or count a game twice.

### 9. Keys aren't always letters

In raw mode the up arrow arrives as Escape, `[`, `A`. Read one character at a time, it would quit the game or type
an A. The program also has to put the terminal back however it ends, including when it's killed.

## How it was checked

- **Scoring:** 50,000 random pairs against the rule stated a different way. The solver's tables match the plain
  scoring for all answers.
- **Solver:** compared with a plain search on 65 random lists.
- **Evil host:** after every reply, the words left are exactly those that fit all replies so far.
- **Terminal:** the real program in a pseudo-terminal, including arrow keys, leaving halfway and being killed.
- **57 deliberate breakages:** 51 were caught the first time. Two of the misses were code that did nothing,
  now removed. The other four are caught by new tests.

One bug turned up while rereading the code: the game kept the very string the player was typing into, so clearing the
input line would have wiped the guess. It keeps a copy now, and a test covers it.

## Limits

- Only tried on Linux, by tests and not by a person.
- 6,510 allowed guesses is fewer than the original game has, so some real words are refused.
- The answers were picked by rules plus a hand-made list of exclusions. A few dull words will have slipped through.
- Changing the answer list changes the puzzles from then on. A test fails if that happens by accident.
- The solver looks one guess ahead, so its averages are good but not the best possible.
- The day changes at midnight on your computer's clock, and changing the clock lets you cheat.
- Anyone can read the answers in `data/answers.txt`.

## Try next

- Look two guesses ahead for the first few candidates, and see how far 3.373 comes down.
- Let the evil host look ahead too.
- Six-letter words: which parts still assume five?

## Licence

The code is under the MIT License; see `LICENSE` at the top of the repository. The word lists come from
[SCOWL](http://wordlist.aspell.net/), through the npm package `wordlist-english` 1.2.1. Their notices are in
`data/COPYRIGHT-SCOWL`.
