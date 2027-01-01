"""The whole job: photos in, panoramas out."""

from dataclasses import dataclass

import numpy as np

from . import blend, camera, canvas, homography
from .features import find_features, match
from .image import resize, sample, to_linear, to_srgb

WORK_PIXELS = 400_000     # photos are shrunk to this size for finding matches
MAX_PIXELS = 40_000_000


class StitchError(Exception):
    pass


@dataclass
class Shot:
    """One photo while matching. Lengths are in `scale` photo pixels, measured from the centre."""
    photo: np.ndarray        # uint8: as floats, twenty camera files would fill the memory
    scale: float
    features: object

    @property
    def size(self):
        return self.photo.shape[1] / self.scale, self.photo.shape[0] / self.scale


@dataclass
class Panorama:
    image: np.ndarray               # (height, width, 3), sRGB, 0..1
    mask: np.ndarray                # where there is a picture
    members: list                   # which photos it is made of
    cameras: list                   # f in photo pixels
    kind: str
    closed: bool
    miss: float                     # typical distance between matches, in photo pixels
    gains: np.ndarray
    view: tuple                     # width and height in radians


def prepare(photo):
    height, width = photo.shape[:2]
    scale = max((width * height / WORK_PIXELS) ** 0.5, 1.0)
    w, h = max(round(width / scale), 1), max(round(height / scale), 1)
    gray = photo @ np.array([0.299, 0.587, 0.114], np.float32) / 255
    found = find_features(resize(gray, w, h) if scale > 1 else gray)
    # w and h were rounded, so x and y are not shrunk by exactly the same factor
    found.points = (found.points - [(w - 1) / 2, (h - 1) / 2]) * [width / w / scale, height / h / scale]
    return Shot(photo, scale, found)


def find_links(shots):
    """Compares every photo with every other, so their order doesn't matter."""
    links = []
    for i in range(len(shots)):
        for j in range(i + 1, len(shots)):
            pairs = match(shots[i].features, shots[j].features)
            a, b = shots[i].features.points[pairs[:, 0]], shots[j].features.points[pairs[:, 1]]
            h, good = homography.ransac(a, b)
            if homography.believable(h, a, b, good, shots[i].size, shots[j].size):
                links.append(camera.Link(i, j, h, a[good], b[good]))
    return links


def _measure_gains(shots, cameras, kind):
    """Lays all photos on a small canvas and compares their brightness there."""
    sizes = [s.size for s in shots]
    wide, high = canvas.spread(cameras, sizes)
    small = canvas.make_canvas(cameras, sizes, kind, 400 / max(wide, high))
    directions = small.directions(np.arange(small.width), np.arange(small.height)).reshape(-1, 3)
    light, usable = [], []
    for shot, cam in zip(shots, cameras):
        height, width = shot.photo.shape[:2]
        shrink = max(cam.f / small.scale, 1)
        w, h = max(round(width / shot.scale / shrink), 1), max(round(height / shot.scale / shrink), 1)
        photo = resize(shot.photo, w, h)
        x, y, inside = canvas.look_up(cam, shot.size, directions)
        value = sample(photo, (x / shot.size[0] + 0.5) * w - 0.5, (y / shot.size[1] + 0.5) * h - 0.5) / 255
        light.append(to_linear(value))
        usable.append(inside & (value.max(axis=1) < 0.97) & (value.min(axis=1) > 0.03))
    return blend.find_gains(np.array(light), np.array(usable))


def _trust(shot, x, y):
    """Close to 0 where a photo is burnt out: any other photo knows more about that place."""
    small = resize(shot.photo.max(axis=2), 64, 64)
    brightness = sample(small, (x / shot.size[0] + 0.5) * 64 - 0.5, (y / shot.size[1] + 0.5) * 64 - 0.5) / 255
    return np.clip((1 - brightness) / 0.04, 0.01, 1)


def compose(shots, cameras, kind="auto", max_width=8000, even_out=True):
    """Draws one panorama from photos whose cameras are known."""
    sizes = [s.size for s in shots]
    if kind == "auto":
        kind = canvas.choose_kind(cameras, sizes)
    view = canvas.spread(cameras, sizes)
    if kind == "flat" and max(view) > np.radians(140):
        raise StitchError(f"the view is {np.degrees(max(view)):.0f} degrees wide, too much for a flat picture; "
                          "use sphere or cylinder")
    gains = _measure_gains(shots, cameras, kind) if even_out else np.ones((len(shots), 3))

    # as sharp as the photos are, unless that gets too big
    scale = float(np.median([c.f * s.scale for c, s in zip(cameras, shots)]))
    trial = canvas.make_canvas(cameras, sizes, kind, scale, blend.STEP)
    scale *= min(1, max_width / trial.width, (MAX_PIXELS / trial.width / trial.height) ** 0.5)
    target = canvas.make_canvas(cameras, sizes, kind, scale, blend.STEP)
    if target.width > max_width and target.closed:      # rounding went up
        target = canvas.make_canvas(cameras, sizes, kind, scale - blend.STEP / canvas.TURN, blend.STEP)

    # first decide which photo wins each pixel ...
    best = np.zeros((target.height, target.width), np.float32)
    owner = np.full(best.shape, -1, np.int16)
    for k, (shot, cam) in enumerate(zip(shots, cameras)):
        first, end, top, bottom = target.window(cam, shot.size)
        if not target.closed:
            first, end = max(first, 0), min(end, target.width)
        columns, rows = np.arange(first, end), np.arange(top, bottom)
        x, y, inside = canvas.look_up(cam, shot.size, target.directions(columns, rows))
        value = np.where(inside, blend.closeness(x, y, shot.size), 0)
        if even_out:
            value *= _trust(shot, x, y)
        at = np.ix_(rows, columns % target.width)
        wins = value > best[at]
        best[at] = np.where(wins, value, best[at])
        owner[at] = np.where(wins, k, owner[at])

    # ... then mix them along the borders
    blender = blend.Blender(target.width, target.height, target.closed)
    for k, (shot, cam) in enumerate(zip(shots, cameras)):
        window, around = blender.window(*target.window(cam, shot.size))
        columns, rows = np.arange(*window[:2]), np.arange(*window[2:])
        height, width = shot.photo.shape[:2]
        shrink = max(cam.f * shot.scale / target.scale, 1)
        w, h = max(round(width / shrink), 1), max(round(height / shrink), 1)
        photo = resize(shot.photo, w, h) if shrink > 1.05 else shot.photo
        h, w = photo.shape[:2]
        x, y, _ = canvas.look_up(cam, shot.size, target.directions(columns, rows))
        value = sample(photo, (x / shot.size[0] + 0.5) * w - 0.5, (y / shot.size[1] + 0.5) * h - 0.5) / 255
        if even_out:
            value = to_srgb(to_linear(value) * gains[k].astype(np.float32))
        mine = np.zeros(value.shape[:2], bool)
        keep = rows < target.height
        across = np.ones(len(columns), bool) if target.closed else columns < target.width
        mine[np.ix_(keep, across)] = owner[np.ix_(rows[keep], columns[across] % target.width)] == k
        blender.add(window, around, value, mine)
    mask = owner >= 0
    image = np.clip(blender.finish(), 0, 1) * mask[..., None]
    return image, mask, kind, target.closed, gains, view


def stitch(photos, kind="auto", max_width=8000, even_out=True):
    """Photos are (height, width, 3), uint8.

    Returns (panoramas, photos that overlap with nothing, groups that overlap but can't be one view).
    """
    shots = [prepare(p) for p in photos]
    links = find_links(shots)
    panoramas, alone, misfits = [], [], []
    for members in camera.groups(len(shots), links):
        if len(members) == 1:
            alone += members
            continue
        place = {m: k for k, m in enumerate(members)}
        mine = [camera.Link(place[l.i], place[l.j], l.H, l.a, l.b) for l in links if l.i in place]
        group = [shots[m] for m in members]
        cameras, mine = camera.solve(len(group), mine, float(np.median([max(s.size) for s in group])))
        miss = float(np.median(camera.misses(cameras, mine)))
        if miss > camera.WORST_MISS:
            misfits.append(members)
            continue
        miss *= float(np.median([s.scale for s in group]))
        cameras = camera.straighten(cameras)
        image, mask, used, closed, gains, view = compose(group, cameras, kind, max_width, even_out)
        cameras = [camera.Camera(c.f * s.scale, c.R) for c, s in zip(cameras, group)]
        panoramas.append(Panorama(image, mask, members, cameras, used, closed, miss, gains, view))
    return panoramas, sorted(alone), misfits


def crop(panorama):
    """Cuts away the ragged border: (left, top, right, bottom)."""
    mask = panorama.mask
    step = max(1, max(mask.shape) // 500)
    h, w = mask.shape[0] // step, mask.shape[1] // step
    blocks = mask[:h * step, :w * step].reshape(h, step, w, step).all(axis=(1, 3))
    return tuple(v * step for v in blend.largest_rectangle(blocks))
