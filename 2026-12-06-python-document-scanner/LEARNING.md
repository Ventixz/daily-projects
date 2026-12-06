# Learning: a document scanner from scratch in Python (numpy only, no OpenCV)

**Source:** "How to Build a Kick-Ass Mobile Document Scanner in Just 5 Minutes" (Adrian Rosebrock,
PyImageSearch), listed as "Build A Document Scanner" in the Python / OpenCV section of
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
pyimagesearch.com couldn't be reached from the build environment (the proxy refused it), and OpenCV
and scikit-image aren't installed. So this project follows the tutorial's three steps but none of
its text or code: (1) find edges, (2) find the biggest four-cornered outline, (3) apply a
perspective warp and a local threshold. Every step the tutorial gets from a library call
(`cv2.Canny`, `cv2.findContours`, `cv2.approxPolyDP`, `cv2.getPerspectiveTransform`,
`cv2.warpPerspective`, `skimage.filters.threshold_local`) is **written by hand on numpy**. Pillow
is only used to read and write image files.

> Written by the daily-project routine (Claude), not by the repo owner.

![Pipeline: photo with the detected outline, Canny edges, the flattened page, the thresholded scan](docs/pipeline.jpg)

## Run it

Python 3.10+ with numpy and Pillow (`pip install -r requirements.txt`).

```
python -m docscan scan photo.jpg                 # -> photo-scan.png (black and white)
python -m docscan scan photo.jpg --color -o page.png
python -m docscan scan photo.jpg --debug stages/ # also writes every pipeline stage
python -m docscan scan photo.jpg --aspect sides  # the tutorial's output-size rule, for comparison
python -m docscan demo out/ --seeds 1 2 3        # synthetic photos -> all stages + corner error
python -m unittest discover -s tests -t .        # 58 tests, ~8 s
```

`scan` exits with code 2 when it finds no page. It still writes output, using the whole frame.
Phone photos are rotated by their EXIF orientation before scanning.

**Windows 11 (PowerShell):** `winget install Python.Python.3.13`, then
`py -m pip install -r requirements.txt` and the same commands with `py` in place of `python`. I
only ran it on Linux.

## Layout

| File | What it does | Replaces |
|---|---|---|
| `docscan/filters.py` | separable Gaussian blur, Sobel, Canny (non-max suppression, double threshold, hysteresis), dilation | `cv2.GaussianBlur`, `cv2.Canny` |
| `docscan/geometry.py` | 8-connected components, convex hull (monotone chain), closed-polygon Douglas–Peucker, corner ordering, line fitting and corner refinement | `cv2.findContours`, `cv2.approxPolyDP` |
| `docscan/warp.py` | homography from 4 point pairs, inverse-mapped bilinear warp, true-aspect-ratio recovery | `cv2.getPerspectiveTransform`, `cv2.warpPerspective` |
| `docscan/threshold.py` | local mean threshold on an integral image, plus Otsu as the baseline | `skimage.filters.threshold_local` |
| `docscan/scanner.py` | the pipeline: detect at 500 px tall, warp at full resolution | the tutorial's script |
| `docscan/synth.py` | synthetic "phone photos" of a page with known corners, made with a pinhole camera model | — |

## What I learned

### 1. Canny is four simple steps, and the third is the clever one

Blur, take the Sobel gradient, keep only the pixels that are a maximum *along their gradient
direction* (non-maximum suppression), then threshold with hysteresis. Non-maximum suppression turns
a blurry ramp several pixels wide into a 1-pixel ridge (a test checks a row through a square has
exactly 2 edge pixels). Hysteresis keeps a weak pixel only if it connects to a strong one. Here it's
a repeated vectorised dilation until nothing changes, not a Python flood fill.

**My bug:** I made the thresholds fractions of the strongest gradient so they'd adapt to each
photo's contrast. In an image of pure noise, though, the "strongest gradient" *is* noise, so noise
turned into edges and the scanner "found" a page. Now a strong edge must also be at least a
12-gray-level step (Sobel answers a step of size *d* with 4*d*).

### 2. Use the hull, not the contour

OpenCV traces contours. I label 8-connected edge components and take the **convex hull** of each.
For a page that's the right shape: all the text edges are inside the page outline, so they can't
change its hull. Only the leftmost and rightmost pixel of each row can be on the hull, so I filter
to those first, which cuts thousands of points to a few hundred. One extra step matters: dilating
the edge map by one pixel before labelling. Without it, a border with a 3-pixel break splits into
pieces, and no quad is found (there's a test for this).

### 3. Closed-polygon Douglas–Peucker: choose the split points carefully

`approxPolyDP` on a closed shape has to split it into two open chains, and the split points are
always kept. I split at vertex 0 and the vertex farthest from it. That failed on 1 of 40 photos,
where hull vertex 0 happened to be halfway down the left side: the "quad" kept a fake corner there
and dropped the real top-left corner, 113 px away. The fix is to split at the two vertices
**farthest apart** (two farthest-point passes), which on a convex quad are opposite corners. Then
a final pass drops any vertex within ε of the line through its neighbours. The two fixes cover for
each other, so each one has its own test. That's how the mutation testing below caught it.

### 4. Hull vertices are slightly inside the real corners, so fit lines

Blur rounds the page's corners, so the hull vertex sits slightly inside the true corner. For each
side, I take the edge pixels near it (ignoring 15% at each end, where the rounding is), fit a line
by **total least squares** (SVD of the centred points, so vertical lines work), and intersect
neighbouring lines. On the synthetic photos this cuts the worst corner error from about 20 px to
about 1 px. The first version used a fixed 3-pixel band around each side, and failed when a
Douglas–Peucker corner was 11 px off: the band around the wrong side only caught 26 pixels of the
real edge. Now it refines three times with narrowing bands (8 → 4 → 2 px).

### 5. A homography is an 8×8 linear solve, and the warp has to run backwards

Fix *H*₃₃ = 1. Each point pair then gives two linear equations in the other eight entries, so four
pairs give an 8×8 system (`np.linalg.solve`). For the warp, I loop over **output** pixels and map
each one back through *H*⁻¹ into the photo, sampling bilinearly. Mapping forward would leave holes
and write some pixels twice. A small detail: corners are pixel *centres*, so a side from x=0 to
x=399 spans 400 pixels. The tutorial's size rule loses one (`test_no_page_returns_whole_frame`
caught this).

### 6. The tutorial's output size gets the page's shape wrong, and fixing it needs the focal length

The tutorial sets the output width to the longer of the top and bottom sides, and the height to
the longer of the left and right sides. Foreshortening shrinks the far side and the near side by
different amounts, so a tilted page comes out stretched. On 60 synthetic photos the aspect ratio
was off by **8.8% on average and 38.6% at worst**.

![The tutorial's rule gives 0.61 for a page that is really 0.773; the corrected version gives 0.771](docs/aspect.jpg)

The fix is from Zhang & He, *Whiteboard scanning and image enhancement* (2007). Assume a pinhole
camera with square pixels and its centre at the image centre. Then the four corners determine the
camera's **focal length**, and with it the real ratio of the page's two side directions in 3D.
Result: **0.4% median and 0.7% worst** aspect error, and the focal length matches the synthetic
camera's 960 px to within a few pixels.

Part of this only showed up through testing. If the page is tilted about **one axis only**, one
pair of sides stays parallel, the formula divides by nearly zero, and the focal length is mostly
noise. Sometimes that noise looks plausible: one photo gave 1487 px (true 960), which made the page
15% too narrow. Checking that *f* is in a sensible range wasn't enough. What works: move the
corners by ±0.5 px (16 fixed random patterns) and recompute. If *f* moves by more than 10%, don't
trust it, and use a typical phone lens instead (0.8 × the long side; 26 mm-equivalent on a 4:3
sensor is about 0.75). That fallback is only as good as the guess. With a lens of 0.6× or 1.2×,
the photos that fell back had 3–9% aspect error, which still beats the tutorial's rule.

### 7. Local thresholding is about lighting, and my first test didn't show it

`threshold_local` compares each pixel with the mean of its neighbourhood (computed with an
**integral image**: any box sum is four lookups). It turns out my synthetic photos' lighting was
too gentle to show the point: Otsu's single global threshold did just as well. So there's a
dedicated test where light falls from 100% to 30% across the page. Shadowed paper is then darker
than ink on the bright side, Otsu gets F1 < 0.5 on the ink, and the local threshold gets > 0.8.

### 8. Corner ordering: sort by angle, don't pick each corner on its own

The tutorial picks top-left as min(x+y), top-right as min(y−x), and so on, each separately. That
can return one point twice. For a strongly foreshortened page such as (0,0) (200,10) (120,60)
(80,60), the top-right corner is chosen as both top-right and bottom-right. Sorting by angle
around the centroid, then starting at min(x+y), always gives four different, convex-ordered
corners. (I first wrote that the tutorial's rule "breaks at 45°". A sweep over every angle showed
it doesn't, so I corrected the comment.)

## How it was tested

Real phone photos weren't available in the build environment, so `synth.py` makes them. It renders
a text page, places it with a random **3-D camera pose** (tilts up to 35°, a spin up to 25°, a
0.8 × width focal length), and projects it onto a wood-grain table with a pen beside it, a
lighting gradient, a soft shadow and sensor noise. Because the true corners are known, the tests
can measure error in pixels instead of judging by eye:

| 60 photos, 1200 × 900 | found | worst corner error (median / max) | time per scan |
|---|---|---|---|
| camera-model poses | 60/60 | 0.45 / 1.21 px | 0.14 s |
| arbitrary skewed quads (`camera=False`) | 60/60 | 0.47 / 1.34 px | 0.15 s |

58 unittest tests: filters (10), geometry (18), warp and aspect (11), threshold (4), and the
end-to-end pipeline and CLI (15). They check corner error under 2 px on 12 photos, the real aspect
ratio, sub-pixel registration of the flattened page against the original (correlation peaks at
zero shift), no page found in pure noise, small and grayscale inputs, the CLI's output files and
exit codes, and EXIF rotation. The suite passes with `-W error`, and pyflakes is clean.

**Mutation check:** I broke the code 14 ways on purpose, one at a time: no corner refinement, a
vertex-0 split, no collinear cleanup, no non-max suppression, hysteresis without weak pixels, no
contrast floor, always trusting the focal estimate, the tutorial's aspect rule, a global
threshold, no +1 in the output size, the tutorial's corner ordering, no dilation before labelling,
a sign error in the homography, and nearest-neighbour sampling. The first run caught only 9 of the
14. I added the tests for the other 5 (the split, cleanup, focal-trust, ordering and gap tests
above), and now every one of the 14 changes makes at least one test fail.

## Known limits

- **Tested only on synthetic photos.** They're designed to be hard (perspective, uneven light,
  noise, clutter), but real photos also have lens distortion, JPEG artefacts, motion blur, curled
  pages and busy backgrounds. Expect to adjust `min_area_frac` and the Canny thresholds.
- **The whole page must be in frame, on a background that contrasts with it.** A white page on a
  white desk has no outline to find. A page cut off by the frame has a fifth "corner" at the image
  border, and the result is wrong (a page sticking out of the frame was where the first test run
  went wrong).
- **Clutter touching the page joins its outline** and changes the hull. The tutorial has the same
  weakness.
- **The aspect correction assumes the principal point is at the image centre and the photo is
  uncropped.** For a cropped photo, pass `--focal` or use `--aspect sides`.
- Pure numpy is slower than OpenCV (about 0.15 s per 1200×900 photo here), but fine for
  one-off scans.
