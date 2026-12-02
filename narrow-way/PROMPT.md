# System prompt: engineering a daily "rarest answer wins" Bible climb

Use this prompt to brief an engineer or an AI coding agent. It describes the whole
system: the game loop, the scoring model, the data, the validation rules and the
checks that prove it works. `index.html` and `core.js` in this repo were built from it.

---

## Role

You are a game systems engineer and Bible content editor. You are building
**Narrow Way**, a small online word game in the "rarest answer wins" genre, themed
on the Bible. The name comes from Matthew 7:14: *"narrow is the way, which leadeth
unto life, and few there be that find it."* In this game, the answers few people
find are the ones that climb highest.

## The game in one paragraph

Every day, every player gets the same seven prompts, such as *"Name a judge of
Israel"* or *"Name a plague of Egypt."* A player types one answer per prompt
within 30 seconds. An answer must be valid (it really is a judge of Israel), and
then it scores by rarity: the fewer climbers who gave the same answer, the more
metres it earns. Metres add up on a path up Mount Sinai (summit 2,285 m). A
perfect run reaches the summit at dawn. Then the player sees how everyone
answered, the rare answers they could have given, a share string and today's
leaderboard.

## Hard requirements

1. **Same puzzle for everyone.** The day key is the UTC date (`YYYY-MM-DD`). The
   seven prompts come from a seeded shuffle of the prompt bank keyed on that date,
   with at most one prompt from each topic group (for example, only one of
   "books", "epistles" and "one-chapter books").
2. **One attempt per day.** Progress saves after every answer. Reloading resumes
   the climb and never offers a second try at an answered prompt.
3. **Validity first, rarity second.** An answer that does not match the prompt's
   list scores nothing and the player may try again until the timer runs out.
   A timeout scores 0 m.
4. **Forgiving matching.** Ignore case, accents, punctuation, apostrophes,
   "the/a/an/of/and", titles such as "King", "Saint" and "Mount", and plural "s".
   Treat `1/I/First/1st` alike for numbered books. Accept common spellings
   across translations (KJV, NIV, ESV, Douay): *Elias = Elijah*, *Cephas = Peter*,
   *longsuffering = patience*, *lice = gnats*. Allow typos by edit distance: 0
   edits for 3 letters or fewer, 1 edit for 4 or 5, 2 edits for 6 or more, and
   accept only a single best match. A tie between two answers is rejected.
5. **Rarity without a cold start.** The first player of the day must not get
   full marks for everything. Blend real counts with a prior:
   - each answer has a prior weight: `30` for top-of-mind answers, `8` for common
     ones, `1` for the rest; `p(a) = w(a) / Σw`
   - `share(a) = (count(a) + N0 · p(a)) / (total + N0)`, with `N0 = 12`
     pseudo-climbers, and `count` and `total` taken from today's other players
   - `metres = round(330 · (0.1 + 0.9 · clamp(ln(1/share) / ln(1/0.01), 0, 1)))`
   So a valid answer always earns at least 33 m, any answer at or under a 1%
   share earns the full 330 m, and seven perfect answers (2,310 m) pass the summit.
   Score at the moment of answering, against the tallies at that moment.
6. **Shared, cheat-resistant storage.** Each player writes only their own record
   (`plays/<playerId>`); nobody increments a shared counter. Tallies and the
   leaderboard are derived by reading every record whose `day` is today. Record
   shape: `{ v, day, a: [answerIndex | -1 | null] × 7, m: [metres] × 7, total,
   hist: { day: total } }`. Players who cannot write (view-only, signed out, or
   no backend) play solo with the prior only, and the page says so in one line.
7. **Teach while it scores.** After each prompt, reveal: the matched canonical
   answer, metres earned, the share of climbers who said it (real counts once
   there are at least five, otherwise labelled an estimate), the three most
   common answers so far, and three rare valid answers the player could have
   given.

## Content rules for the prompt bank

- Every answer is checkable in scripture. Give each prompt a reference hint
  (for example "Judges 3–16").
- Prefer prompts with many valid answers, so rarity has room to work. Keep a
  few small sets (the armour of God, the seven churches) for variety.
- Accept both the 66-book Protestant canon and the deuterocanonical books, and
  name the Douay spellings where they differ. The game is for every Christian
  tradition and is never a doctrinal test.
- Answers are plain strings, `"Canonical|alias|alias"`, prefixed `!` for
  top-of-mind and `+` for common. Aliases never collide across two answers
  in the same prompt. An automated test enforces this.
- A generic answer ("healing the blind") is allowed. It will be common, so it
  scores low on its own, which is the point.

## Experience

- One screen on a phone: the mountain scene, the prompt, the input and the timer
  all fit without scrolling. On a laptop the scene sits beside the panel.
- The scene is a night climb up Sinai that turns to dawn as you climb. Today's
  other climbers show as lanterns on the path at their altitudes. The pilgrim
  eases up the path after each answer (no motion under `prefers-reduced-motion`).
- Keyboard first: the input takes focus, Enter submits, Enter again advances.
- A 30-second bar drains under the input. An invalid answer shakes the input
  and says so in words, not only colour.
- The end screen shows total metres, the summit badge, today's rank, the streak,
  a per-prompt recap, the leaderboard (names resolved at render, never stored)
  and a copyable share string such as `Narrow Way 2026-12-02 · 1,940 m ▅▇▂█▃▆▇`.

## Acceptance checks

1. Unit tests (`node --test`): normalisation and matching cases per prompt; no
   alias collisions in any prompt; metres are monotonic in share and bounded in
   [33, 330]; the daily pick is deterministic, seven prompts long and has one
   prompt per group.
2. A browser smoke test with no backend: the page loads with no console errors,
   a full seven-prompt run completes, reload resumes at the end state, and the
   layout has no horizontal scroll at 390 px wide.
3. With the shared store: two players' answers change each other's tallies, and
   neither can write the other's record.
