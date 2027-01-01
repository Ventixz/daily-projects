"""Evens out the exposure and hides the seams."""

import numpy as np

LEVELS = 5
STEP = 2 ** LEVELS     # windows start at multiples of this, so that their pyramids line up


def find_gains(light, usable):
    """How much to brighten each photo so that overlapping parts agree.

    light:  (photos, pixels, channels) amounts of light on a shared small canvas
    usable: (photos, pixels) where a photo has a pixel that isn't burnt out or black
    Solved for the logarithm of the gains, where "twice as bright" is a plain difference.
    """
    m = usable.astype(np.float64)
    shared = m @ m.T
    np.fill_diagonal(shared, 0)
    weight = shared / max(shared.max(), 1)
    gains = np.ones((len(light), light.shape[2]))
    for c in range(light.shape[2]):
        total = (light[..., c] * m) @ m.T        # [i, j]: light of photo i where it overlaps photo j
        ratio = np.where(weight > 0, np.log(np.maximum(total.T, 1e-9) / np.maximum(total, 1e-9)), 0)
        # for every pair: log gain i - log gain j = ratio[i, j]; the small extra term keeps the average at 1
        a = np.diag(weight.sum(axis=1)) - weight + 1e-4 * np.eye(len(light))
        gains[:, c] = np.exp(np.linalg.solve(a, (weight * ratio).sum(axis=1)))
    return gains


def closeness(x, y, size):
    """1 in the middle of a photo, 0 at its edge. At each pixel the photo with the highest value wins."""
    return (np.clip(1 - np.abs(x) * 2 / size[0], 0, 1) * np.clip(1 - np.abs(y) * 2 / size[1], 0, 1)).astype(np.float32)


KERNEL = np.array([1, 4, 6, 4, 1], np.float32) / 16


def _pad(a, axis, amount, around):
    pad = [(0, 0)] * a.ndim
    pad[axis] = (amount, amount)
    return np.pad(a, pad, mode="wrap" if around and axis == 1 else "edge")


def _take(a, axis, start, step, count):
    index = [slice(None)] * a.ndim
    index[axis] = slice(start, start + step * (count - 1) + 1, step)
    return a[tuple(index)]


def reduce(a, around=False):
    """Blurs and keeps every second pixel. `around` joins the left and right edges."""
    for axis in (0, 1):
        n = (a.shape[axis] + 1) // 2
        p = _pad(a, axis, 2, around)
        a = sum(k * _take(p, axis, i, 2, n) for i, k in enumerate(KERNEL))
    return a


def expand(a, shape, around=False):
    """Twice the size again, smoothly."""
    for axis in (0, 1):
        n = shape[axis]
        p = _pad(a, axis, 1, around)
        m = a.shape[axis]
        out = np.empty(a.shape[:axis] + (2 * m,) + a.shape[axis + 1:], np.float32)
        before, here, after = (_take(p, axis, i, 1, m) for i in range(3))
        even, odd = [slice(None)] * a.ndim, [slice(None)] * a.ndim
        even[axis], odd[axis] = slice(0, None, 2), slice(1, None, 2)
        out[tuple(even)] = (before + 6 * here + after) / 8
        out[tuple(odd)] = (here + after) / 2
        a = _take(out, axis, 0, 1, n)
    return a


def split(a, around=False):
    """Laplacian pyramid: fine detail, coarser detail, ..., and what is left."""
    bands = []
    for _ in range(LEVELS):
        small = reduce(a, around)
        bands.append(a - expand(small, a.shape, around))
        a = small
    return bands + [a]


def join(bands, around=False):
    a = bands[-1]
    for band in reversed(bands[:-1]):
        a = expand(a, band.shape, around) + band
    return a


class Blender:
    """Mixes photos band by band: fine detail over a few pixels, broad colour over a wide strip.

    Photos are added one at a time, each in its own window of the canvas.
    """

    def __init__(self, width, height, closed):
        self.closed = closed
        self.size = height, width
        h, w = (-(-height // STEP) * STEP, -(-width // STEP) * STEP)
        self.full = h, w
        self.colour = [np.zeros((h >> k, w >> k, 3), np.float32) for k in range(LEVELS + 1)]
        self.weight = [np.zeros((h >> k, w >> k, 1), np.float32) for k in range(LEVELS + 1)]

    def window(self, first, end, top, bottom):
        """Grows a window for the blur and to multiples of STEP. Returns it and whether it goes all round."""
        h, w = self.full
        first, top = ((v - 2 * STEP) // STEP * STEP for v in (first, top))
        end, bottom = (-(-(v + 2 * STEP) // STEP) * STEP for v in (end, bottom))
        top, bottom = max(top, 0), min(bottom, h)
        if not self.closed:
            return (max(first, 0), min(end, w), top, bottom), False
        if end - first >= w:
            return (0, w, top, bottom), True
        return (first, end, top, bottom), False

    def add(self, window, around, colour, mask):
        first, end, top, bottom = window
        weight = mask[..., None].astype(np.float32)
        for k, band in enumerate(split(colour, around)):
            if k:
                weight = reduce(weight, around)
            columns = np.arange(first >> k, end >> k) % self.colour[k].shape[1]
            rows = slice(top >> k, bottom >> k)
            self.colour[k][rows, columns] += band * weight
            self.weight[k][rows, columns] += weight

    def finish(self):
        bands = [c / np.maximum(w, 1e-6) for c, w in zip(self.colour, self.weight)]
        height, width = self.size
        return join(bands, self.closed)[:height, :width]


def largest_rectangle(mask):
    """(left, top, right, bottom) of the biggest area without a hole."""
    heights = np.zeros(mask.shape[1] + 1, int)      # the extra 0 at the end closes every open rectangle
    best, box = 0, (0, 0, 0, 0)
    for y, row in enumerate(mask):
        heights[:-1] = np.where(row, heights[:-1] + 1, 0)
        open_ = []                                  # (left edge, height), lowest first
        for x, height in enumerate(heights.tolist()):
            left = x
            while open_ and open_[-1][1] >= height:
                left, tall = open_.pop()
                if tall * (x - left) > best:
                    best, box = tall * (x - left), (left, y + 1 - tall, x, y + 1)
            open_.append((left, height))
    return box
