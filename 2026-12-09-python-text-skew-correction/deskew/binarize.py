"""Grayscale -> foreground mask, using Otsu's threshold written from scratch."""

from __future__ import annotations

import numpy as np


def otsu_threshold(gray: np.ndarray) -> int:
    """Return the threshold t that best splits ``gray`` into two classes.

    Pixels <= t form one class and pixels > t the other. Otsu picks the t that
    maximises the between-class variance ``w0 * w1 * (mu0 - mu1)**2``. Every
    candidate is scored in one vectorised pass over the 256-bin histogram using
    cumulative sums, so this is O(256) after the histogram is built.
    """
    if gray.dtype != np.uint8:
        raise TypeError(f"expected uint8 image, got {gray.dtype}")
    hist = np.bincount(gray.ravel(), minlength=256).astype(np.float64)
    total = hist.sum()
    if total == 0:
        raise ValueError("empty image")

    levels = np.arange(256, dtype=np.float64)
    w0 = np.cumsum(hist)                 # pixels at or below t
    w1 = total - w0                      # pixels above t
    sum0 = np.cumsum(hist * levels)
    sum1 = sum0[-1] - sum0

    with np.errstate(divide="ignore", invalid="ignore"):
        mu0 = sum0 / w0
        mu1 = sum1 / w1
        between = w0 * w1 * (mu0 - mu1) ** 2
    between[~np.isfinite(between)] = -1.0  # one class empty: not a split

    best = between.max()
    if best <= 0:
        # A flat image: nothing to split. Put everything in the low class.
        return int(gray.max())
    # Several t can tie (empty bins between two peaks). Take the middle of the
    # tied run, which is what you would choose by eye.
    ties = np.flatnonzero(between >= best * (1 - 1e-12))
    return int(ties[len(ties) // 2])


def binarize(gray: np.ndarray, dark_text: bool = True) -> np.ndarray:
    """Return a bool mask that is True on text pixels.

    The tutorial inverts the image first (``cv2.bitwise_not``) so text becomes
    white-on-black, because OpenCV treats non-zero pixels as the object. Here the
    mask itself plays that role: ``dark_text=True`` means ink is darker than
    paper.
    """
    if gray.size == 0 or gray.min() == gray.max():
        # A single grey level has no ink in it. Without this check, Otsu's
        # fallback t = max would mark a blank white page as solid text.
        return np.zeros(gray.shape, dtype=bool)
    t = otsu_threshold(gray)
    return gray <= t if dark_text else gray > t


def foreground_points(mask: np.ndarray) -> np.ndarray:
    """Return the (x, y) pixel coordinates of every True pixel, as float64."""
    ys, xs = np.nonzero(mask)
    return np.column_stack([xs, ys]).astype(np.float64)


def row_extremes(mask: np.ndarray) -> np.ndarray:
    """Return just the leftmost and rightmost foreground pixel of each row.

    The convex hull of all foreground pixels equals the hull of these points:
    any pixel strictly between two others on the same row is inside their
    segment, so it can never be a hull vertex. This turns ~10^5 points into at
    most 2 * height, before the hull code runs.
    """
    rows = np.flatnonzero(mask.any(axis=1))
    if rows.size == 0:
        return np.empty((0, 2))
    sub = mask[rows]
    left = sub.argmax(axis=1)
    right = sub.shape[1] - 1 - sub[:, ::-1].argmax(axis=1)
    pts = np.concatenate([
        np.column_stack([left, rows]),
        np.column_stack([right, rows]),
    ]).astype(np.float64)
    return np.unique(pts, axis=0)
