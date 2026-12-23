# Learning: a document scanner

**Source:** "How to Build a Kick-Ass Mobile Document Scanner in Just 5 Minutes" by Adrian Rosebrock
(pyimagesearch.com), listed under Python → OpenCV in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The site couldn't be reached from the build environment (the proxy refused the host). So this follows the
tutorial's well-known three steps (find edges, find the page's outline, flatten and threshold it), not its
text or code.

The tutorial calls OpenCV for each step. Here every step is written out with NumPy, and Pillow is used only
to read, resize and write images. That's the point of the project: `cv2.Canny` and
`cv2.warpPerspective` are one line each to call, and most of what there is to learn is inside them.

> Written by the daily-project routine (Claude), not by the repo owner.

| Photo, with the outline it found | Scan |
|---|---|
| <img src="example/outline.jpg" width="330"> | <img src="example/scan.png" width="330"> |

The "photo" is computer-generated, like every photo used here. **The scanner hasn't been tried on a real one.**

## Running it

```sh
pip install -r requirements.txt            # numpy, pillow, pytest
python tools/synth.py out/photo.jpg        # make a sample photo
python -m docscan out/photo.jpg -o out/scan.png --debug out/outline.jpg
python -m pytest -q                        # 63 tests, about 35 s
```

| Option | |
|---|---|
| `--mode bw\|gray\|color` | black and white (default), or only flattened |
| `--aspect auto\|a4\|letter\|legal` | the page's proportions; `auto` works them out from the photo |
| `--corners "x,y x,y x,y x,y"` | skip detection and use these, in any order |
| `--rotate 90\|180\|270` | turn the result clockwise |
| `--debug FILE` | save the photo with the outline drawn on it |

The output format follows the file name, `.pdf` included.

## Layout

```
docscan/image.py      blur, Sobel, Canny, connected components, bilinear sampling, adaptive threshold
docscan/geometry.py   convex hull, hull -> quad, corner order, homography, true aspect ratio
docscan/detect.py     finds the page
docscan/scan.py       the pipeline: locate -> warp -> clean
tools/synth.py        photographs an imaginary page, so the right corners are known exactly
```

## What I learned

### 1. Canny is four small ideas in a row

Blur, so noise doesn't look like edges. Sobel, to get the gradient. **Non-maximum suppression**: keep a pixel
only if it's the peak *across* the edge, which turns a wide slope into a thin line. **Hysteresis**: keep a
weak edge only if it's connected to a strong one.

Ties matter in the third step. A perfectly sharp step has the same gradient on both sides, so `>` twice
deletes the edge and `>=` twice draws it double. Using `>` on one side and `>=` on the other keeps one pixel.

### 2. Finding the page: outlines *and* insides

The tutorial takes the largest contours and picks the first that simplifies to four points. Here:

- **Every connected edge gets a convex hull**, and the hull is cut down to four sides. Each step drops the side
  whose loss adds the least area and extends its neighbours until they meet. So the pixel staircase goes
  first, then a dog-eared corner, *and the missing tip comes back*.
- **The regions between the edges are candidates too.** Clutter that touches the page spoils its outline, but
  not its inside. A gap in the outline does the reverse. Each has a test that fails without it.
- **Two checks reject false pages.** Every side needs an edge under at least 75% of its length, and the
  gradient must run squarely across it. The second one exists because plain noise passed the first: it has
  edges everywhere, but they point in random directions.
- **Five pairs of thresholds are tried**, and the largest good quad wins. No single pair suits both a pale desk
  and a busy one. "Largest" is what keeps a box printed on the page from winning.

### 3. Fit lines, don't pick pixels

A corner is a bad thing to measure: one pixel, often rounded or creased. A side has hundreds of samples. So
each side is measured again along its whole length, to a fraction of a pixel. A line is fitted to those points,
outliers are dropped, and the corners are where the lines cross.

Detection runs on a copy with a 500-pixel short side, and the corners are scaled back up. That's where
half-pixels bite. With pixel centres at whole numbers, the image starts at -0.5, so scaling is
`(x + 0.5) * s - 0.5`. Plain `x * s` shifts everything, and the tests catch it.

### 4. Ordering corners: a popular trick breaks

The usual recipe says the top-left corner has the smallest `x + y`, the top-right the smallest `y - x`, and so
on. For a page turned by about 41° or more, one corner can win twice and another is lost. That happened in 492
of 3,000 random camera angles (tilts to 40°, turns to 45°). Sorting by angle around the centre always gives
four different corners.

### 5. A homography, and why you warp backwards

Four point pairs give eight equations for the eight unknowns of a 3×3 matrix (its scale is free). Points are
centred and scaled first, or the system mixes numbers of size 1 and 10 million.

The warp goes over the *output* pixels and looks each one up in the photo. Going the other way leaves holes
wherever the page gets stretched.

### 6. The photo knows the page's real shape

A tilted page looks shorter than it is. The usual fix is to use the longest visible sides, and for steep
angles that's badly wrong: in a set of 40 random views the ratio was off by up to 44%.

But the sheet's sides are perpendicular in the real world, and that's enough to solve for the camera's focal
length. With the focal length known, the true width-to-height ratio follows. In the same 40 views it came
within 0.2% whenever it could be used.

It can't always be used. If either pair of opposite sides looks parallel, the focal length cancels out of the
equation. This happens when the page is tilted about only one axis. `true_aspect` then returns `None`, and the visible
sides are used, with the error above. If you know the paper size, pass `--aspect`. The method also assumes an
uncropped photo, because it needs the lens to point at the image centre.

### 7. Shadow multiplies

One threshold can't separate ink from paper when paper in shadow is darker than ink in the light. So each pixel is
compared with the average around it. A summed-area table makes that average cost the same for any window size.
It needs float64, because float32 running sums drift over a few megapixels.

My first version called a pixel ink if it was 10 levels darker than its surroundings, and the letters came out
bloated. Shadow scales paper and ink *together*, so the test should be a fraction. "20% darker" gave clean
letters. The cost is that faint pencil can vanish; use `--mode gray` for that.

## How well it works

I made 100 new synthetic photos (900×1200) with random tilt, turn, desk colour, grain, noise and shadow. None had been
used while tuning. I also ran the tutorial's steps on them, with real OpenCV.

| | this project | tutorial's steps |
|---|---|---|
| page found | **98** | 85 (2 more were wrong by over 20 px) |
| mean corner error | **0.21 px** | 4.6 px |
| worst corner error | 3.3 px | 19 px |

The two misses were pale, grainy desks. The photos come from my own generator, so treat this as a comparison, not
as a success rate for real life. The comparison script isn't in the repo.

**Deliberate breakages.** I broke the code 26 ways, one at a time, and the tests now catch 25. Several
slipped through at first and needed new tests. One extra check turned out to be redundant, so I removed it. The
one still uncaught removes a guard in `hull_to_quad` against extending two sides that meet on the wrong side. 2,000 random
shapes never needed it, so it may be unnecessary.

**Against OpenCV.** Gray conversion, Sobel, Canny and the homography are compared with `cv2`. That test is skipped
if OpenCV isn't installed.

**Speed.** A 12-megapixel photo takes about 1.8 s and 325 MB.

## What it doesn't do

- Curled or folded pages. One homography only describes a flat sheet.
- Pages cut off by the edge of the photo. Pass `--corners` if all four are at least visible.
- Lens distortion.
- Knowing which way is up. A page turned more than about 45° comes out sideways; use `--rotate`.
- Reading the text (OCR).
