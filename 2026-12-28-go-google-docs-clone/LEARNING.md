# Learning: a Google Docs clone in Go

**Source:** "Google Docs Clone", a video tutorial (youtu.be/0_GJ1w_iG44) listed under Dart/Flutter in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).

Several people edit one formatted document at the same time, each in their own browser, and everyone ends up
with the same text. The video couldn't be opened from the build environment, so this follows its title, not its
content. There is no Flutter here either: the server is Go and the page is plain JavaScript, both without
dependencies. Merging edits is usually left to a library. Here it is the point, so it's written by hand.

> Written by the daily-project routine (Claude), not by the repo owner.

## Run it

Needs Go 1.25 or newer.

```sh
make run        # then open http://127.0.0.1:8080 in two windows
make test       # also needs Node 22; the browser tests need Playwright and are skipped without it
```

`./bin/docs -addr :8080 -data some/dir` changes the address and where documents are kept.

What it does: bold, italic, underline and three heading levels; undo that leaves other people's work alone;
other people's carets and selections; writing on while the connection is down; every past version, with
restore; separate links for editing and for reading.

## Layout

```
ot/op.go           the merging: compose, transform, invert
store/store.go     order of edits, log on disk, listeners, carets
server.go          HTTP: pages, POST an edit, stream everything
web/ot.js          the same algorithm as ot/op.go
web/session.js     one tab's copy: what's sent, what's waiting, undo
web/connection.js  stream and retries
web/lines.js       "Enter", "make this a heading" and so on, as edits
web/editor.js      the contenteditable element
web/app.js         toolbar, people, sharing, history
```

## What I learned

### 1. An edit is a walk over the document

"Insert at 5" stops being true as soon as somebody else inserts at 2. So an edit is written as a walk from start
to end: keep 5, insert "x", keep the rest. Quill's Delta format, which this resembles, has the nice idea that a
document is the special case that only inserts. Then applying an edit and joining two edits are one function,
`Compose`.

`Transform(a, b)` takes two edits of the same document and returns `a'` and `b'` with

    document · a · b'  =  document · b · a'

That equation is the whole promise of the program, and it makes a perfect property test. `TestLaws` checks it
on 100,000 random triples, together with "joined edits equal separate edits" and "undo undoes".

### 2. Let the server decide the order

Two people type at the same spot. Whose text goes first? It doesn't matter, as long as everyone gives the same
answer. The server puts edits in one order, and the earlier one goes on the left. If both set the same
formatting, the later one wins.

With one order, a tab only has to track three things (`web/session.js`):

    server's document → inflight → buffer → screen

One edit is in flight at a time, and whatever is typed meanwhile gathers in the buffer. An incoming edit is
transformed past both before it reaches the screen.

### 3. Make the last newline untouchable

A document always ends with a newline, which carries the last line's heading level. Two people could each
delete it, or type after it. The rule "every edit must end by *keeping* something" rules that out in one line
of validation. Transforming and joining both preserve the property, so no combination of valid edits breaks it.

### 4. Count characters the same way on both sides

JavaScript's `"👍".length` is 2, Go's `len` gives 4, and a cut through the middle of the pair makes text that
JSON can't carry. Everything here counts Unicode code points. `TestJavaScriptAgrees` feeds 20,000 random cases
from the Go version to the JavaScript one and compares the resulting *edits*, not just the text.

One code point still isn't one visible character: 👍🏽 is two. For Backspace the page asks the browser what it
would delete (`getTargetRanges`) and so gets emoji and whole words right for free.

### 5. A lost answer is not a lost edit

If a POST fails, was the edit saved? The tab can't know. So every edit has a number, the tab repeats it until it
works, and the server skips numbers it already has. Those numbers are in the log, so this also holds when the
server crashes between saving and answering.

An edit counts as accepted only when it comes back on the stream, in its place among everyone else's. That
leaves no question about whether the answer or somebody's edit came first. `test/live.test.mjs` runs four
clients that lose requests and every fourth answer, have their streams cut, and see the server killed.

### 6. Undo has to move too

Undo means taking back *my* last edit, not the last edit. Each undo step is the inverse of an edit, and each
incoming edit is worked through the whole stack, top to bottom. A step that others have already undone turns into
an edit that does nothing, and is skipped.

### 7. contenteditable: draw everything yourself, except for input methods

Letting the browser edit the page and then working out what happened is miserable. Here every `beforeinput`
event is cancelled, turned into an edit, and the changed lines are drawn again.

Input methods for Japanese and others can't be cancelled. While one is active the page is left alone and
incoming edits wait. Afterwards the page is compared with the document and the difference becomes the edit.

### 8. A read link must not leak the history

A reader's stream says "send me everything since revision 0". Answered literally, that hands over every deleted
sentence. Readers get one joined edit instead, in which text that was typed and deleted has cancelled out.

The read link is a hash of the edit link, so it can't be turned back into one, and nothing extra has to be
stored.

## Mistakes along the way

- **An empty id counted as a document.** The lookup compared a missing map entry (`""`) with the id asked for
  (`""`). A test of silly ids found it.
- **Untidy edits went into the log as they were sent.** Edits have one canonical form, but only transformed ones
  were being put into it. The server now does that to each edit first.
- **200,000 arguments.** `make(...parts)` overflowed the stack on a large restore.
- **Quadratic joining.** Copying the text on every merge would have let one valid request of 200,000 single
  letters block a document for a long time. Text now grows in place when the op owns it.
- **A test that failed at random.** The bad-network test demanded a number of lost answers that didn't always
  occur. That also made one deliberate breakage look caught when it wasn't, so I ran all of those for the
  browser code again after fixing the test.

## How it was tested

50 tests: 24 in Go (server and storage run with the race detector), 17 in Node for the browser code, 9 in Chromium.

- **The merge:** the three laws above on 100,000 random cases, and 1,500 simulated sessions of three people with
  late, repeated and bunched messages, including undo and redo.
- **The log:** cut at every single byte, reopened and written to again.
- **The page:** two people typing at once, the server killed and restarted, an input method interrupted by
  somebody else's edit, text that looks like HTML.

I also broke the code on purpose in 46 places, one at a time. The tests missed 7 at first. One of those was a
condition that did nothing, now removed, and 5 are caught after new tests. One is still missed: `editor.sync()`
in `web/app.js`, which reads the caret again just before somebody else's edit is drawn. It matters only if that
edit lands in the instant between moving the caret and the browser reporting the move, and I found no reliable
way to make that happen in a test.

## Limits

- Tested on Linux, in Chromium only. No other browser, no phone, and input methods only through Chromium's
  simulated one.
- No accounts. Whoever has a link has the document, and a link can't be taken back. Names are whatever people
  type.
- No lists, images, links, tables or comments. Pasting brings in plain text only.
- One server process per data directory; nothing stops you from starting two, and that would damage the logs.
- Documents stay in memory once opened, with their whole history, and there's no way to delete one except
  deleting its file.
- 200,000 characters per document. If two people hit the limit at the same moment, one of them is stopped and
  has to reload, losing the edits that weren't saved.
- Edits typed offline live in the tab. The browser warns before closing it, but a crash loses them.
- It speaks plain HTTP. Put a proxy with HTTPS in front before using it beyond your own machine. HTTP/2 there
  also lifts the browser's limit of six open connections, and so about six open documents, per site.

## Try next

1. Lists: another attribute on the newline, like headings.
2. Snapshots, so that opening a document doesn't replay its whole history.
3. Pasting with formatting, by walking the pasted HTML and keeping only what the document can hold.
4. Keep unsent edits in IndexedDB so that they survive a crash.

## License

Licensed under the MIT License; see the LICENSE file at the repository root.
Idea from the video tutorial "Google Docs Clone" (youtu.be/0_GJ1w_iG44), listed in project-based-learning;
no code was taken from it.
