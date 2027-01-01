# Learning: stitching photos into a panorama

**Source:** "Image Stitching with OpenCV and Python", listed under Python/OpenCV in
[practical-tutorials/project-based-learning](https://github.com/practical-tutorials/project-based-learning).
The tutorial wasn't consulted. It lets OpenCV do the work in a few calls; here those calls are the project, so
everything from finding corners to blending is written in NumPy. Pillow reads, writes and resizes the images.

The method follows two papers by Matthew Brown and David Lowe ("Automatic Panoramic Image Stitching using Invariant
Features", 2007) and Brown, Szeliski and Winder ("Multi-Scale Oriented Patches", 2005), from memory.

> Written by the daily-project routine (Claude), not by the repo owner.

<img src="example/before-after.jpg" width="720" alt="Four overlapping photos of a pagoda with different brightness, and the single wide picture made from them">

*The four "photos" were cut from one real picture, tilted and given different exposures, so the right answer is known.*

## Running it

Needs Python 3.10 or newer (built on 3.13), `numpy` and `pillow`.

```sh
pip install numpy pillow
python -m pano example/photo*.jpg -o panorama.jpg
python -m pano holiday/ -o panorama.jpg --crop      # a whole folder, in any order
python tests/run.py                                 # 81 tests, about 20 s on four cores
```

A folder may hold several panoramas and unrelated photos: each panorama gets its own file, and the rest is listed.
`--projection flat|cylinder|sphere` overrides the automatic choice, and `--help` shows the other options.

**When taking photos:** stay in one spot, turn the camera, and let neighbours overlap by a third or more.

## Layout

```
pano/features.py     corners, what they look like, which ones match
pano/homography.py   one photo's points -> another's, despite wrong matches
pano/camera.py       where each camera pointed, and its zoom
pano/canvas.py       the sphere around you -> a flat picture
pano/blend.py        brightness, seams, cropping
pano/image.py        blur, resize, look up between pixels
pano/stitch.py       all steps in order
pano/cli.py          files and messages
tools/shoot.py       takes made-up photos inside a 360° picture
```

## What I learned

### 1. Look for corners, and describe them loosely

A plain wall looks the same everywhere, and an edge looks the same along its length. Only a corner can be found
again. Each one is described by 64 brightness samples from a *blurred* patch, so being half a pixel off hardly
matters. Subtracting the average and dividing by the contrast removes exposure. Turning the patch to the
corner's own direction removes camera tilt.

Taking the strongest corners puts them all on one busy bush. Here each corner scores by its distance to the
nearest stronger one, which spreads them out.

### 2. A good match has no runner-up

The best match can still be bad. It's better to ask whether it's much better than the *second* best. A window in a row of
equal windows fails that test, as it should.

### 3. Let the matches vote

Many matches are still wrong, and averaging would mix them in. RANSAC picks four at random, computes the mapping they
imply, and counts how many others agree. Wrong matches disagree in different ways; right ones all agree. Then the
mapping is fitted again to everyone who agreed, until the group stops changing.

Random matches also agree a little. The pair only counts if the agreeing ones outnumber 8 + 0.3 × the matches in the
overlap.

### 4. Solve for cameras, not for pictures

Chaining pairwise mappings adds up their errors, and around a full circle the ends don't meet. If the camera
only turned, each photo is just three angles and a zoom. All of them are adjusted together until every match in every
pair fits best ("bundle adjustment").

The zoom comes out of the photos themselves: only the right focal length turns the mappings into pure
rotations. So the program tries 300 and keeps the best. That start matters. For telephoto shots, starting at a fixed
guess got stuck in 276 of 464 random set-ups, and starting from this estimate in none.

### 5. Lookalikes need a third opinion

In one test on a real scene, two photos that hardly overlapped agreed on 84 matches, all about 450 pixels wrong,
because the rock looked alike. No check on that pair alone could tell. But the link contradicted the other 16. The
program now leaves out each suspect link in turn and keeps the version where the contradiction goes away.
The error went from 1.34° to 0.05°.

Blaming the link with the biggest error isn't enough, because a strong false link drags honest ones off.

### 6. Work backwards when drawing

Going from photo to panorama leaves holes. Going from each panorama pixel back to the photo never does.

A flat picture keeps lines straight but stretches the sides, and can't reach 180°. So wide views are laid on a
sphere. "Left" and "right" then get slippery: a photo can lie across the cut, and one that
shows the sky straight above touches every column.

### 7. Exposure is a multiplication, but only of light

Twice the light isn't twice the pixel value, as files store values on a curve. So pixels are converted to
light first. There, each photo needs one factor per colour, and with logarithms that becomes a small set of linear
equations.

Burnt-out pixels are left out of that sum. They also lose to any other photo of the same place: darkening a white
sky only makes it grey.

### 8. Blend each size of detail differently

A hard seam shows, and a wide fade makes ghosts. So the picture is split into bands: fine detail switches over within a few
pixels, broad colour over about a hundred. In a full circle, the bands have to wrap around as well, or a line shows
where the ends meet.

## How it was checked

- **Known answers:** photos were "taken" inside 360° pictures, so the real angles are known. On three real scenes
  (Machu Picchu, a reef and a forest; not included, as they aren't mine to share), 52 photos in six sets gave:

  | | Largest error |
  |---|---|
  | Turn between any two photos | 0.05° |
  | Zoom | 0.08% |

  These photos had different exposure, noise, darker corners and random tilt.
- **The maths:** derivatives against small steps, and results against the true cameras: they never fit better.
- **Size:** eight 12-megapixel photos took 24 s and 1.5 GB.
- **Deliberate breakages:** 73, one at a time. 48 were caught the first time. Seven of the misses were code that did
  nothing, now removed, and 14 are caught by new tests. Four are still missed: one only affects speed, one makes no
  difference to the result, and two shift it by less than the tests can see.

## Limits

- **No real panorama series was tried.** All test photos were cut from finished pictures. They have no lens distortion,
  no moving people and no step to the side between shots.
- Lens distortion isn't corrected, so wide-angle phone photos may show small steps at the seams.
- Something that moves can appear twice or cut in half. Seams run halfway between photos and don't avoid people.
- Photos taken from different places are refused if they don't fit, unless the scene is far away.
- Plain sky, water or snow alone has no corners to match.
- Every photo is compared with every other, so hundreds of photos get slow.
- Only tried on Linux.

## Try next

- Let the seam look for the path where both photos agree, so it goes around people.
- Estimate one distortion number for all photos along with the cameras.
- Look up photo pixels with a sharper filter than straight-line interpolation.

## Licence

The code is under the MIT License; see `LICENSE` at the top of the repository. The pictures in `example/` are made from
`china.jpg`, a photo by [danielbuechele](https://www.flickr.com/photos/danielbuechele/6061409035/) under
[CC BY 2.0](https://creativecommons.org/licenses/by/2.0/), which comes with scikit-learn. It was cut, tilted, and changed
in brightness.
