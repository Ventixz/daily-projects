# Handoff: Narrow Way (Bible rare-answer climb), 2026-12-02

## What was built

- A daily Bible word game in the "rarest answer wins" genre (the format Krillion
  popularised), made original: the prompts, Sinai night-climb theme, scoring and code are
  all new.
- `PROMPT.md` is the engineering prompt, written first; the game was built from it.
- Live, private artifact: https://claude.ai/artifact/FZKi7BqghacRWh7Voe8SzU
  (shared database: `db` with per-player write rules, `user` with the profile scope).
- Code: parked in `narrow-way/` on branch `ccr-87c7b18f-dmzd9m` of `Ventixz/daily-projects`. The session could not create a new repo (GitHub integration lacks that permission). Create an empty private `Ventixz/narrow-way` and move it there (MIT).

## Verified

- `npm test`: 10/10 unit tests pass (matching, alias collisions, scoring bounds,
  cold start, daily pick, tally, streak).
- `npm run smoke`: full 7-prompt run at 390 px and 1280 px, invalid-answer message,
  reload resumes at the end state, no horizontal overflow, no console errors.
- Shared store: `plays` is empty at publish time. A write to another player's record at
  the `interact` level was refused by the rules.
- Content: a separate checker reviewed all 35 prompts. Applied: removed Abimelech
  (judges), widened waters to include pools, renamed the Genesis 5 prompt so Noah's sons
  count, and added honeycomb, censer, widow of Nain and Pilate's wife. Rejected: the
  "Asaph"/"Amos" aliases in Matthew 1 stay, because NA28/NRSV read those names; Barak
  stays as a judge because NIV 1 Samuel 12:11 lists him.

## Not verified

- A real two-person session on the shared database (it needs a second account). The
  rules check stands in for it.

## Sharing caveat (important)

The artifact is private. Only people it is shared with can open it. Write access
follows claude.ai sharing levels: on a personal plan, only the owner and people invited
by email as Editors can post a climb. Viewers and public-link visitors from outside the
organization can play, but their climbs stay on their own device, and the page tells
them so. A fully public game needs a real backend (for example Firebase or a Cloudflare
Worker with KV) behind the same `plays/<id>` record shape.

## Code index

### `core.js` (no DOM, used by the page and by the tests)
| Lines | Section |
|---|---|
| 6–16 | `CFG`: summit 2,285 m, 330 m per answer, prior N0 = 12, 30 s timer |
| 19–325 | `BANK`: 35 prompts `{id, g (group), q, ref, drop?, a: ["!Top|alias", "+Common", "Rare"]}` |
| 327–340 | `NUMS`, `DROP`, `tokens()`: normaliser (accents, hyphens, numbers, filler words) |
| 342–357 | `lev()`: bounded edit distance |
| 359–383 | `prepare()`: builds the alias→answer map and weights, records collisions |
| 386–403 | `match()`: exact, then singular, then fuzzy with a single best match |
| 406–423 | `share()`, `metresFor()`, `score()`, `ranked()`: rarity model |
| 426–437 | seeded `daily()` pick, one prompt per group |
| 439–455 | `tally()` of today's records, `streak()` |

### `index.html`
| Lines | Section |
|---|---|
| 6–110 | CSS: plan comment, tokens, layout (stack below 900 px, two columns above) |
| 112–125 | Markup: scene with altitude readout, panel with title, leg bars, view, note |
| 123–150 | State, localStorage, `body()` record shape, `save()` write chain |
| 155–235 | Scene: `draw()` SVG (sky that warms toward dawn, stars, ridges, switchbacks, lanterns, pilgrim), `place()`, `climbTo()` animation |
| 237–380 | Views: `render()` intro/play, `begin()`, `tick()` timer, `submit()`, `commit()`, `revealView()`, `doneView()`, share text, leaderboard names |
| 381–418 | Shared store: `clean()`, `connect()` (db and user, own record merge, live query `day == today`) |
| 419–433 | Boot: `resume()` (expired open prompt counts as a timeout), `start()` |

### Tests
- `test/core.test.js`: node:test unit suite.
- `test/smoke.mjs`: serves the repo, drives Chromium through a full climb.

## Next steps (ideas)

- Add prompts (target 60 or more so the daily sets repeat less often). `npm test` guards
  alias collisions.
- Optional thumbnail for the artifact card (pages using the database get no automatic
  screenshot).
- A public backend if the game should reach people outside claude.ai sharing.

## Skill learnings

Reusable lessons to add to a skill:
- A rarity game needs a prior to avoid the cold start: `(count + N0·w/Σw)/(total + N0)`,
  with a log-scaled score floored at 10%.
- Shared counters on the artifact database: never increment. Each viewer writes
  `coll/{self}`, and everyone derives totals from a query.

These weren't written into a skill this session: the skills folder lives on the Windows
machine, which wasn't attached.
