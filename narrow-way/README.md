# Narrow Way

A daily Bible word game in the "rarest answer wins" style. Everyone gets the same seven
prompts each day, such as *Name a judge of Israel* or *Name a plague of Egypt*. You
have 30 seconds per prompt. A true answer climbs the path up Mount Sinai, and the fewer
people who gave the same answer, the higher it takes you. Seven perfectly rare answers
reach the 2,285 m summit at dawn.

The name comes from Matthew 7:14: *"narrow is the way, which leadeth unto life, and few
there be that find it."*

## How it works

- **Daily set.** The UTC date seeds a shuffle of 35 prompts, with one prompt per topic
  group per day.
- **Matching.** Answers are checked against curated lists with translation variants
  (KJV, NIV, ESV, Douay), deuterocanonical books, number forms (`1`, `I`, `First`) and
  small typos.
- **Rarity.** Real answer counts blend with a prior of 12 pseudo-players, so the first
  climber of the day doesn't get full marks for everything. A valid answer earns 33 to
  330 m on a log scale of its share. See `PROMPT.md` for the formula.
- **Online play.** Hosted as a claude.ai artifact with a shared database. Each player
  writes only their own record, and tallies and the leaderboard are derived from
  everyone's records for the day. Opened anywhere else, it plays solo on estimates.

## Files

| File | What it is |
|---|---|
| `PROMPT.md` | The system prompt the game was engineered from: rules, scoring, data model, acceptance checks |
| `core.js` | Prompt bank, answer matcher, rarity scoring, daily pick, tallies (browser and Node) |
| `index.html` | The game page: mountain scene, prompt/reveal/summit views, shared-store wiring |
| `test/core.test.js` | Unit tests for matching, scoring and the daily pick |
| `test/smoke.mjs` | Playwright run: full climb, reload resume, no sideways scroll at 390 and 1280 px |

## Run it

```sh
npm test          # unit tests
npm run smoke     # browser smoke test (needs Playwright with Chromium)
python3 -m http.server   # then open http://localhost:8000 to play solo
```

## Adding prompts

Add an entry to `BANK` in `core.js`:

```js
{ id: "x", g: "group", q: "Name ...", ref: "Book 1:1", a: ["!TopOfMind", "+Common|alias", "Rare"] }
```

`!` marks answers most people think of first, `+` marks common ones. `npm test` fails if
two answers in one prompt share an alias.

## License

MIT © 2026 Cherub Destine Benson
