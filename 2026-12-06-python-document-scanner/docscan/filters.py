"""Image filters on float32 grayscale arrays: blur, gradients, Canny edges, dilation.

Everything here is plain numpy. Convolutions are written as sums of shifted
slices of an edge-padded array, which is fast enough for small kernels and
keeps the maths visible.
"""
from __future__ import annotations

import numpy as np


def gaussian_kernel(sigma: float, radius: int | None = None) -> np.ndarray:
    """1-D Gaussian kernel that sums to 1. Radius defaults to ceil(3*sigma)."""
    if sigma <= 0:
        raise ValueError("sigma must be positive")
    if radius is None:
        radius = max(1, int(np.ceil(3 * sigma)))
    x = np.arange(-radius, radius + 1, dtype=np.float64)
    k = np.exp(-(x * x) / (2 * sigma * sigma))
    return (k / k.sum()).astype(np.float32)


def convolve1d(img: np.ndarray, kernel: np.ndarray, axis: int) -> np.ndarray:
    """Correlate `img` with a 1-D kernel along `axis`, replicating edge pixels."""
    r = len(kernel) // 2
    pad = [(0, 0), (0, 0)]
    pad[axis] = (r, r)
    p = np.pad(img, pad, mode="edge")
    out = np.zeros(img.shape, dtype=np.float32)
    n = img.shape[axis]
    for i, w in enumerate(kernel):
        if w == 0:
            continue
        sl = [slice(None), slice(None)]
        sl[axis] = slice(i, i + n)
        out += w * p[tuple(sl)]
    return out


def gaussian_blur(img: np.ndarray, sigma: float) -> np.ndarray:
    """A 2-D Gaussian is separable: blur rows, then columns."""
    k = gaussian_kernel(sigma)
    return convolve1d(convolve1d(img.astype(np.float32), k, 1), k, 0)


def sobel(img: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Return (gx, gy). Sobel = smoothing [1,2,1] across x derivative [-1,0,1]."""
    smooth = np.array([1, 2, 1], dtype=np.float32)
    diff = np.array([-1, 0, 1], dtype=np.float32)
    gx = convolve1d(convolve1d(img, diff, 1), smooth, 0)
    gy = convolve1d(convolve1d(img, smooth, 1), diff, 0)
    return gx, gy


def _shift(a: np.ndarray, dy: int, dx: int) -> np.ndarray:
    """out[y, x] = a[y + dy, x + dx], zero outside."""
    out = np.zeros_like(a)
    h, w = a.shape
    ys, yd = (slice(dy, h), slice(0, h - dy)) if dy >= 0 else (slice(0, h + dy), slice(-dy, h))
    xs, xd = (slice(dx, w), slice(0, w - dx)) if dx >= 0 else (slice(0, w + dx), slice(-dx, w))
    out[yd, xd] = a[ys, xs]
    return out


def non_max_suppression(mag: np.ndarray, gx: np.ndarray, gy: np.ndarray) -> np.ndarray:
    """Keep a pixel only if it is a local maximum along its gradient direction.

    The direction is rounded to one of four: 0, 45, 90, 135 degrees. That
    thins a blurry ramp several pixels wide down to a 1-pixel ridge.
    """
    angle = (np.degrees(np.arctan2(gy, gx)) + 180.0) % 180.0
    sector = (((angle + 22.5) // 45).astype(np.int8)) % 4
    # neighbours (dy, dx) along the gradient for each sector (y grows downward)
    dirs = {0: (0, 1), 1: (1, 1), 2: (1, 0), 3: (1, -1)}
    keep = np.zeros(mag.shape, dtype=bool)
    for s, (dy, dx) in dirs.items():
        fwd = _shift(mag, dy, dx)
        back = _shift(mag, -dy, -dx)
        # >= on one side and > on the other breaks ties on flat ridges
        keep |= (sector == s) & (mag >= fwd) & (mag > back)
    return np.where(keep, mag, 0.0).astype(np.float32)


def dilate(mask: np.ndarray, iterations: int = 1) -> np.ndarray:
    """Binary dilation with a 3x3 square."""
    m = mask.astype(bool)
    for _ in range(iterations):
        grown = m.copy()
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dy or dx:
                    grown |= _shift(m, dy, dx)
        m = grown
    return m


def hysteresis(strong: np.ndarray, weak: np.ndarray) -> np.ndarray:
    """Keep weak pixels only if they connect (8-way) to a strong pixel.

    Grows the strong set into the weak set until it stops changing. Each
    step is a vectorised dilation, so this runs in numpy, not Python loops.
    """
    candidates = strong | weak
    edges = strong.copy()
    while True:
        grown = dilate(edges) & candidates
        if np.array_equal(grown, edges):
            return edges
        edges = grown


def canny(
    img: np.ndarray,
    sigma: float = 1.4,
    low: float = 0.1,
    high: float = 0.25,
    min_contrast: float = 12.0,
) -> np.ndarray:
    """Canny edge detector. `low` and `high` are fractions of the strongest gradient.

    Steps: blur, Sobel gradients, non-maximum suppression, double threshold,
    hysteresis. Returns a boolean edge map.

    Relative thresholds adapt to the photo's contrast, but on an image with
    no real edges the "strongest gradient" is just noise, and noise becomes
    edges. So a strong edge must also be at least a `min_contrast` gray-level
    step. Sobel's response to a step of size d is 4d.
    """
    if not 0 <= low <= high:
        raise ValueError("need 0 <= low <= high")
    blurred = gaussian_blur(img, sigma) if sigma > 0 else img.astype(np.float32)
    gx, gy = sobel(blurred)
    mag = np.hypot(gx, gy)
    thin = non_max_suppression(mag, gx, gy)
    peak = float(thin.max())
    hi = max(high * peak, 4.0 * min_contrast)
    lo = min(low * peak, hi)
    strong = thin >= hi
    weak = (thin >= lo) & ~strong
    return hysteresis(strong, weak)
