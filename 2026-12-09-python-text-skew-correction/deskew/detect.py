"""The two skew detectors, plus the end-to-end ``deskew`` call."""

from __future__ import annotations

import math

import numpy as np

from .binarize import binarize, row_extremes
from .geometry import min_area_rect
from .rotate import rotate


def skew_by_min_area_rect(mask: np.ndarray) -> float:
    """The tutorial's method: the angle of the tightest box around all ink.

    This is fast and works on a clean block of text. It has two weaknesses,
    both shown in the tests:

    * one speck of noise far from the text stretches the box and tilts it;
    * a box looks the same after a 90° turn, so the answer is only known
      modulo 90°. It is reported in (-45, 45].
    """
    pts = row_extremes(mask)
    if len(pts) == 0:
        raise ValueError("no foreground pixels")
    return min_area_rect(pts).angle


def _profile_score(xs: np.ndarray, ys: np.ndarray, angle_deg: float) -> float:
    """How sharp the row histogram is after turning the ink by -angle.

    Each point is projected onto the normal of a baseline at ``angle_deg`` and
    binned at 1 px. When lines are level, ink piles into a few bins with empty
    gaps between them. The sum of squared differences between neighbouring bins
    (Postl's criterion) rewards exactly that.
    """
    a = math.radians(angle_deg)
    # Screen y is down. The baseline at CCW angle a points along (cos a, -sin a)
    # in image coords, so the normal coordinate is x·sin a + y·cos a.
    r = xs * math.sin(a) + ys * math.cos(a)
    r -= r.min()
    # Linear splatting: a point at 3.3 adds 0.7 to bin 3 and 0.3 to bin 4.
    # Plain floor() binning is aliased by the pixel grid. At 45° the pixel rows
    # project 0.707 px apart, so 1 px bins alternately catch one or two of
    # them. That spiky histogram beats every real angle, and the search ends
    # stuck at ±45°.
    i = np.floor(r).astype(np.intp)
    f = r - i
    hist = np.bincount(i, weights=1 - f, minlength=i.max() + 2)
    hist += np.bincount(i + 1, weights=f, minlength=i.max() + 2)
    return float(np.sum(np.diff(hist) ** 2))


def skew_by_projection_profile(
    mask: np.ndarray,
    max_angle: float = 45.0,
    precision: float = 0.05,
    max_points: int = 200_000,
) -> float:
    """Search for the angle that makes text lines level.

    Coarse to fine: try every 1° in [-max_angle, max_angle], then search ±1
    step around the best at a tenth of the step, and repeat until the step is
    below ``precision``. Only ink coordinates get rotated, never the image, so
    each candidate costs one ``bincount``.

    Unlike the box fit, a few stray pixels barely change the histogram. It
    still needs several lines of text (or at least one long line) to work.
    """
    ys, xs = np.nonzero(mask)
    if xs.size == 0:
        raise ValueError("no foreground pixels")
    if xs.size > max_points:
        # Even sampling keeps the profile's shape and bounds the cost.
        step = xs.size // max_points + 1
        xs, ys = xs[::step], ys[::step]
    xs = xs.astype(np.float64)
    ys = ys.astype(np.float64)

    lo, hi, step = -max_angle, max_angle, 1.0
    best = 0.0
    while True:
        n = int(round((hi - lo) / step)) + 1
        candidates = np.linspace(lo, hi, n)
        scores = [_profile_score(xs, ys, a) for a in candidates]
        best = float(candidates[int(np.argmax(scores))])
        if step <= precision:
            break
        lo, hi = max(best - step, -max_angle), min(best + step, max_angle)
        step /= 10
    return best


METHODS = {
    "profile": skew_by_projection_profile,
    "rect": skew_by_min_area_rect,
}


def detect_skew(gray: np.ndarray, method: str = "profile", dark_text: bool = True) -> float:
    """Threshold ``gray`` with Otsu and return its skew angle in degrees."""
    try:
        fn = METHODS[method]
    except KeyError:
        raise ValueError(f"unknown method {method!r}; choose from {sorted(METHODS)}") from None
    return fn(binarize(gray, dark_text=dark_text))


def deskew(gray: np.ndarray, method: str = "profile", dark_text: bool = True,
           expand: bool = True) -> tuple[np.ndarray, float]:
    """Return ``(straightened_image, detected_angle)``."""
    angle = detect_skew(gray, method=method, dark_text=dark_text)
    fill = 255 if dark_text else 0
    return rotate(gray, -angle, expand=expand, fill=fill), angle
