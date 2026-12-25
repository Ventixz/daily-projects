# Learning: a line chart, with D3's maths written by hand

**Source:** "Learn to create a line chart using D3.js" (freeCodeCamp), listed under JavaScript → D3.js in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The site couldn't be reached from the build environment (the proxy refused the host). So this builds what the
title asks for, and doesn't follow the tutorial's text or code.

With D3, a line chart is mostly calls to `scaleLinear`, `scaleTime`, `axisBottom` and `line`. Here those parts
are written out, and the page uses no libraries. D3 is installed only for the tests, as the answer key.

> Written by the daily-project routine (Claude), not by the repo owner.

| The whole record | Zoomed in, dark mode |
|---|---|
| <img src="example/light.png" width="420"> | <img src="example/dark.png" width="420"> |

## Running it

```sh
npm start                  # then open http://localhost:8000 (uses Python's built-in web server)
npm install && npm test    # 25 tests, about 2 s
npm run test:browser       # 10 more in Chromium; needs Playwright, see the top of the file
```

Opening `index.html` straight from disk doesn't work, because browsers block JavaScript modules on `file://`.

- **Hover** to read every line at the nearest date.
- **Drag** to zoom in; **double-click** to zoom out.
- **Arrow keys** do the same reading without a mouse: Shift jumps 12 rows, Home and End go to the ends, and
  Escape closes the reading, then zooms out.
- **Open a CSV** of your own: ISO dates in the first column, numbers in the rest. It stays in the page.

## Layout

```
src/ticks.js    round-number ticks, and widening an axis to round numbers
src/time.js     calendar ticks and date labels
src/scale.js    value <-> pixel
src/line.js     points -> SVG path, straight or smooth, with breaks
src/search.js   binary search for the nearest date
src/data.js     CSV reading, and finding missing rows
src/layout.js   puts those together: every position in the picture, no browser needed
src/chart.js    draws the layout as SVG; mouse, touch and keyboard
src/app.js      the page around it
```

Keeping `layout.js` free of the browser means most of the chart can be tested in plain Node.

## What I learned

### 1. A scale is one line, and the axis is the hard part

A scale maps a value to a pixel: find how far along the data it is, then go that far along the screen. SVG's y
grows downwards, so the y scale just gets its range backwards. Run it in reverse and you have hovering: pixel
to date, then a binary search for the nearest row.

### 2. Round ticks are 1, 2 or 5 times a power of ten

Divide the range by the number of ticks you'd like, then pick the closest round step. "Closest" is judged by
ratio, so the switch from 1 to 2 happens at √2, not 1.5.

The step is best stored upside down when it's below 1. `3 * 0.1` is `0.30000000000000004`, but `3 / 10` is
`0.3`. Dividing whole numbers gives clean ticks without rounding afterwards.

### 3. Time doesn't count in tens

Months have different lengths, so "every month" can't be a number of milliseconds. The code keeps a list (1, 5,
15, 30 seconds, … 1 or 3 months, 1 year), picks one by ratio, then walks the calendar.

Labels need care too. "Feb, Mar, Apr" never says which year, so the first tick gets it on a second line.
Everything is in UTC: `new Date('1958-03-01')` is midnight UTC, which is still February in California. The
browser tests run in the Los Angeles time zone to catch that.

### 4. Smoothing can invent data

An ordinary smooth curve swings past its points and draws peaks that never happened. The monotone curve limits
each point's slope, and makes it flat at every peak and trough, so the line always stays between neighbours.

### 5. Missing isn't zero, and absent isn't missing

- **An empty cell:** `Number('')` is `0`, which would draw a crash to zero. It's kept as `null`, and the line breaks.
- **An absent row:** the CO₂ file has no row at all for some months. Nothing marks the hole, so a simple chart
  draws straight across it. Here a break goes wherever the spacing is unusually long.

"Unusually long" first meant 1.5 times the median. That would break weekday-only data at every weekend, so it's
compared with the 90th percentile instead.

### 6. Zooming needs one more point on each side

Draw only the rows in view and the line stops short of the edges. So one extra row is drawn each side, and a clip
path trims the rest.

## Bugs the tests found

- **An endless loop.** For a tiny range at a huge value (1e17 to 1e17 + 32), tick numbers pass 2⁵³, where `i++`
  no longer changes `i`. One odd CSV would have frozen the tab. Found by random ranges checked against D3.
- **An axis that ran away.** Widening −256,518 … 104,276 with a tick count of 1 never settles, because each pass
  makes the step bigger. After 10 passes the axis reached ±500,000,000. D3 keeps the original range, and now so
  does this. The chart itself always asks for at least 2.
- **`-0`** as a tick, where D3 has `0`.
- **"Dec 20" cut in half** at the right edge. Labels are now pushed back inside, and ticks thin out if labels
  would touch.

## How it was checked

- **Against D3 7.9:** 50,000 random ranges for ticks and rounding (identical), 20,000 time windows from
  milliseconds to centuries (identical), 20,000 scale values and 5,000 lines with gaps (equal to within rounding).
- **In Chromium:** hovering, zooming, letting go outside the chart, keyboard, bad files, and axis labels at two
  widths over windows from 60 ms to about 300 years.
- **33 deliberate breakages:** 31 were caught the first time. The two misses were the clip path and choosing the
  same file twice. Both now have tests that catch them.

## Limits

- Only tested in Chromium. Touch has code but no test, and there's no zooming by touch.
- Dates must be ISO and are read as UTC. Offsets such as `+02:00` are refused.
- At most 8 lines, because the palette has 8 colours, and the table stops at 2,000 rows.
- Every row is drawn, even when there are far more rows than pixels, so very long files will feel slow.
- Gap finding is a guess based on spacing, and can be wrong for irregular data.

## Try next

- Thin out long series, keeping each pixel column's lowest and highest value.
- Pinch to zoom.
- Animate the axes when zooming, which is where D3's transitions start to earn their place.
