# Learning: a live movie voting app in TypeScript

**Source:** "Build a Full Stack Movie Voting App with Test-First Development using Mocha, React, Redux and
Immutable" by Tero Parviainen
(<https://teropa.info/blog/2015/09/10/full-stack-redux-tutorial.html>), listed under JavaScript → React in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
I didn't open the tutorial for this build. The project follows its idea: a server holds the vote as one pure
state function, and phones and a results screen follow along live. The code is new.

> Written by the daily-project routine (Claude), not by the repo owner.

![The host screen during a match](example/host.png)

<img src="example/voter-dark.png" width="260" alt="The voter's phone in dark mode, with a vote for Spirited Away">

## What it is

A group can't agree on a movie. The host types a list, everyone opens a page on their phone, and movies meet
two at a time. The winner of each match goes to the back of the queue, and so do both movies after a tie. The
last one left is what you watch.

## Run it

You need Node 22.18 or newer, which runs TypeScript files directly.

```sh
npm install
npm start               # this computer only: http://localhost:8090
npm start -- --lan      # let phones on your Wi-Fi join
```

It prints two links: one for voters, and one for the host. Keep the host link private, because whoever has it
runs the tournament.

```sh
npm test                # 40 tests, about 2 seconds
npm run typecheck
npm i --no-save playwright && npx playwright install chromium
npm run test:browser    # 7 tests in real Chromium
```

## Where to start reading

| File | What it does |
|---|---|
| `src/core.ts` | the rules, as one pure function |
| `src/protocol.ts` | the messages, and who may see what |
| `src/server/journal.ts` | saving and recovering |
| `src/server/identity.ts` | voter tokens and the host key |
| `src/server/server.ts` | sockets, permissions, limits |
| `src/client/model.ts` | what the browser knows, also a pure function |
| `src/client/connection.ts` | reconnecting and resending |
| `src/client/main.tsx` | the React screens |

## What this project teaches

### 1. Put the rules in a pure function

`reduce(state, action)` returns a new state or a reason for refusing. It has no clock, network or randomness.
Three things come almost free:

- **Tests are short.** 2,000 random tournaments are played in well under a second. Each one checks that *n*
  movies need exactly *n* − 1 decided matches and that every loser loses once.
- **Saving is easy.** See part 3.
- **"Nothing changed" is easy to spot.** Repeating the same vote returns the very same object, so the server
  knows there is nothing to save or send.

The React side works the same way: `update(model, event)` holds the tricky cases, tested without a browser.

### 2. Say which round you mean

Suppose Alien wins round 1 and meets Ran in round 2. A slow phone's "vote for Alien" from round 1 now arrives.
It still names a movie on screen, so checking the title isn't enough. Every vote carries a round number, and
old ones are refused. The number never restarts, even in a new tournament.

The same number fixes the host's double click on "End match". Without it, the second click would end the next
match before anyone had voted.

### 3. Save the actions, not the state

`data/journal.jsonl` holds one line per action. Starting up means running them all through `reduce` again.

- **Save first, then change.** If the disk is full, the vote is refused and nothing changes.
- **A torn last line is normal.** A crash can cut a write in half. That line was never confirmed, so it's
  dropped. A test cuts the file at every single byte.
- **Damage anywhere else isn't.** The server stops and names the line, instead of carrying on with a wrong
  score.
- **A failed write needs cleaning up.** Otherwise the next good line is glued to half a bad one.

### 4. One person, one vote, no accounts

The server gives each browser a random id plus a signature (HMAC) of that id. It can check the pair later
without storing a list, and nobody can invent one. The signing key is kept on disk, or a restart would turn
everyone into a new voter with a second vote.

This stops accidents and simple scripts, not determined cheats: a private window counts as a new person.

### 5. Send each person only what they should see

Hiding the score with CSS or React isn't hiding it, since anyone can read the socket's messages. `viewFor`
leaves the live score out of what voters receive. Of course, if the host screen is on a projector, the whole
room can see it.

### 6. Many clients at once

- **Batching.** If 200 votes each triggered an update to 200 phones, that would be 40,000 messages. Changes within
  50 ms go out together.
- **Clients that stop reading.** Their messages pile up in the server's memory, so past 1 MB they're dropped.
- **Clients that vanish.** A sleeping laptop never says goodbye. The server pings, and drops whoever doesn't
  answer.
- **Reconnecting.** Waits grow from half a second to 15, with some randomness so that a restarted server
  isn't hit by everyone at the same moment.

### 7. Show the click before the server confirms it

A tap is shown as selected straight away and kept as *pending*. Other people's votes arriving in the meantime
don't undo it, and an error does. A vote made with no connection is sent after reconnecting, but only if that
match is still on.

## Bugs found along the way

- An error message stayed on screen after the host fixed the list and started successfully.
- The "New tournament" form used to close on submit, so a refused list had to be typed again.
- The "vs" in the results was added by CSS, so it was missing from the page's actual text.

## Deliberate breakages

I broke the code in 36 ways, one at a time, and ran the tests on each. The first run missed 4: a failed write
left half-done, updates not batched, clients that stop reading, and opening the host link in a tab that
already shows the page. Each got a new or stricter test, and all 36 are now caught.

The batching test did exist, but it stopped counting as soon as the first update came and never saw the
other 199.

## Limits

- Tested on Linux with Chromium only, and not on real phones.
- There's no HTTPS. On shared Wi-Fi, someone could read the host key off the network.
- Saved votes survive the server crashing, but a power cut may lose the last few (there's no `fsync`).
- One tournament at a time per server.

## Things I'd do next

- A QR code on the host screen for the voter link.
- An optional countdown that ends each match.
- Separate rooms, each with its own journal.
