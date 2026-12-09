# Learning: text skew correction, without OpenCV

**Source:** "Text skew correction with OpenCV and Python" by Adrian Rosebrock (PyImageSearch,
2017), listed in the Python section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
pyimagesearch.com couldn't be reached from the build environment (the proxy refused it), so this
follows the tutorial's well-known pipeline (invert → Otsu threshold → `cv2.minAreaRect` over all
ink pixels → rotate back), not its text or code. Every OpenCV call in that pipeline is written here
from scratch with numpy. Pillow only reads and writes files and renders test pages. OpenCV is used
in one optional test file, to check the from-scratch pieces against it.

> Written by the daily-project routine (Claude), not by the repo owner.

![Input skewed 7°, the same input with one speck of dust, and the straightened output](docs/before_after.png)

The top panel is the tutorial's method working. The middle panel shows it breaking: one 4×4-pixel
speck in the corner drags the minimum-area box from +6.87° to −6.83°. The bottom panel is the second
detector (projection profile). It ignores the speck, reads +6.96° and straightens the page.

## What it is

- `python -m deskew scan.png -o straight.png` reports the skew angle and writes the corrected image.
- `--method rect` is the tutorial's min-area-rectangle detector. `--method profile` (the default) is
  a projection-profile search that tolerates noise.
- Angles are in degrees, and **positive means the text is rotated counter-clockwise on screen**.

## Run it

You need Python 3.10+ with numpy and Pillow (`pip install -r requirements.txt`).

```
python -m unittest -v                          # 40 tests, ~2 s (4 skip without OpenCV)
pip install -r requirements-dev.txt            # optional: enables the OpenCV cross-checks
python -m deskew examples/skewed.png -o straight.png
python -m deskew examples/skewed_dusty.png --method rect     # watch it get the sign wrong
python examples/make_figure.py                 # regenerates docs/before_after.png
```

```
$ python -m deskew examples/skewed_dusty.png --method rect
skew: -6.83° (clockwise)
$ python -m deskew examples/skewed_dusty.png
skew: +6.96° (counter-clockwise)
```

Other flags: `--light-text` for light text on a dark background, and `--keep-size` to keep the
original canvas the way the tutorial does (corners get clipped).

**Windows 11 (PowerShell):** `winget install Python.Python.3.13`, then
`py -m venv .venv; .venv\Scripts\Activate.ps1; pip install -r requirements.txt; py -m unittest`.
I only tested on Linux (Python 3.13, numpy 2.5, Pillow 13, OpenCV 5.1 for the cross-checks).

## Layout

```
deskew/
  binarize.py   Otsu's threshold (vectorised over the histogram), ink mask, per-row extremes
  geometry.py   convex hull (monotone chain), minimum-area rectangle, Rect + angle conventions
  rotate.py     rotation by any angle: inverse mapping + bilinear sampling, expanding canvas
  detect.py     the two detectors (rect, profile) and deskew()
  synth.py      renders text pages and skews them with Pillow, for tests and the demo
  __main__.py   the CLI
tests/          unit tests per module, end-to-end detection, CLI, OpenCV cross-checks
examples/       sample inputs and the script that draws the figure above
```

## What I learned

### 1. The tutorial's method is "fit a box around all the ink"

Threshold the page, collect the coordinates of every ink pixel, and fit the smallest rectangle (at
any angle) around them. For a block of text that rectangle hugs the paragraph, so its angle is the
text's angle. Writing `minAreaRect` myself showed what it actually does:

1. **Convex hull** of the points (Andrew's monotone chain: sort, then build the lower and upper
   chains while popping right turns).
2. **One hull edge always lies along the optimal box** (Freeman & Shapira, 1975). So try each hull
   edge as a box side: project all hull vertices onto the edge direction and its normal, and the
   extents give the box. Keep the smallest. I did this as an O(h²) numpy broadcast instead of
   rotating calipers (O(h)). With a few hundred hull vertices it doesn't matter, and it's much easier
   to verify. A test checks it against a brute-force 0.01° sweep.

A shortcut fell out of thinking about the hull: **only the leftmost and rightmost ink pixel of each
row can be on it**. Any pixel between two others on the same row lies on the segment joining them.
On the sample page that cuts 11,635 ink pixels to 482 points before the Python-level hull loop runs. A test
confirms the hull is identical.

### 2. Why that method is fragile

The box has to contain *every* ink pixel, so one outlier sets its shape. The middle panel of the
figure is one 4×4 speck, and the angle flips sign. Real scans have dust, staple holes, page edges
and margin notes. The tutorial's sample images are clean, which hides this.

The second weakness: a rectangle looks the same after a 90° turn, so the box only knows the angle
**modulo 90°**. Text skewed 60° comes back as −30°. The tutorial's well-known fix-up
(`if angle < -45: angle = -(90 + angle)`) handles that folding for OpenCV's angle convention at the
time. **OpenCV 4.5.1 changed `minAreaRect`'s angle range** from [−90, 0) to (0, 90], and the snippet
gives wrong answers on newer versions. The cross-check test sidesteps the convention: it takes
`cv2.boxPoints` and measures the sides itself. My `Rect.angle` is defined once, in on-screen
counter-clockwise degrees folded into (−45, 45], and tested in both directions.

### 3. A detector that measures the text lines themselves

The projection-profile method asks a different question: at which angle do the text lines lie
flat? For each candidate angle, project every ink pixel onto the normal of a baseline at that angle
and make a histogram. When the angle is right, ink stacks into tall bars (lines) separated by empty
gaps (leading). The score is the sum of squared differences between neighbouring bins (Postl's
criterion), which is highest when the histogram is sharpest.

- Only coordinates get rotated, never the image. So each candidate costs one `np.bincount`.
- Search coarse to fine: every 1° over ±45°, then ±1 step around the best at a tenth of the step,
  down to 0.05°. That's ~130 histograms in total, about 7 ms on a small page.
- A few stray pixels barely change a histogram of tens of thousands of points. With 150 random
  specks it still lands within 0.2°.
- Widening the search to ±90° resolves the 60°-vs-−30° ambiguity, because lines and columns of
  letters give different profiles. The box can never tell them apart.

### 4. The pixel grid fooled my first profile scorer

The first version always answered **±45°** for most inputs. At 45°, pixel rows project onto the
normal 0.707 px apart. With 1-px bins, alternating bins catch one or two of those lattice lines, so
the histogram is spiky purely from aliasing, and that spikiness beat the real answer. The fix is
**linear splatting**: a point that projects to 3.3 adds 0.7 to bin 3 and 0.3 to bin 4. After that,
both detectors stay within 0.3° over a sweep from −44° to +44° in 0.7° steps.

### 5. Rotation: map backwards, and know where the centre is

- **Inverse mapping.** For each *output* pixel, compute where it came from and sample there with
  bilinear interpolation. Pushing input pixels forward leaves holes.
- **Pixel centres are at integers**, so the image centre is `((w-1)/2, (h-1)/2)`, not `(w/2, h/2)`.
  Getting this right is what makes a 90° rotation reproduce `np.rot90` *exactly* (that's a test).
- **Image y points down**, which flips the sign of every angle compared with math class. Every
  module states its convention in a docstring, and there are tests that move a single dot and check
  which way it went.
- The tutorial rotates into a canvas the same size as the input, which clips the page corners.
  `rotate(expand=True)` grows the canvas to `w·|cos| + h·|sin|` by `w·|sin| + h·|cos|`.
  Floating-point noise made a 90° turn one pixel too big until I rounded before `ceil`.

### 6. Otsu's threshold is a 256-element argmax

Otsu chooses the threshold that maximises the between-class variance `w0·w1·(μ0−μ1)²`. With
cumulative sums over the histogram, every candidate is scored at once. Two details:

- **Ties.** Where a histogram has empty bins between its two peaks, every threshold in that gap
  scores the same. OpenCV takes the first, I take the middle of the run. They can differ by 12
  levels and still produce the identical mask, which is what the cross-check asserts.
- **A blank page.** A single grey level has no split, so Otsu falls back to `t = max`, and
  `gray <= t` then marked a **blank white page as solid ink**. The test for "blank page raises"
  caught it. Now a flat image has no ink and the detectors raise `ValueError: no foreground pixels`.

## Testing approach

- Test pages are rendered with Pillow's bundled font and skewed with **Pillow's** `rotate`. The
  expected angle never goes through my own rotation code.
- From-scratch pieces are checked against brute force: Otsu against scoring all 256 thresholds,
  the min-area rectangle against a 0.01° sweep, and the row-extremes shortcut against the full hull.
- Optional cross-checks against OpenCV (`test_opencv_crosscheck.py`, skipped without it): Otsu
  scores, `minAreaRect` areas, the tutorial's exact cv2 pipeline compared with mine on angle, and
  `warpAffine` compared with my rotation (mean pixel difference < 1).

## Limits

- Assumes one dominant text direction. A page with a rotated figure caption or mixed columns gets one
  compromise angle.
- The profile method needs several lines, or one long line. A single short word has no line
  structure to measure, and the box method is the better guess there.
- No perspective correction. Photos of a page taken at an angle need a homography, not a rotation.
- Grayscale only. Colour input is converted on load.

## Stretch ideas

- A Hough-transform detector (vote for lines through ink pixels) as a third method, compared with the
  other two.
- Ignore connected components that are too small or too large before fitting the box, which would
  make the tutorial's method survive dust.
- Rotating calipers for an O(h) min-area rectangle.
