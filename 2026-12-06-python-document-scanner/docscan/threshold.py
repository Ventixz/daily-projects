"""Thresholding for the black-and-white "scanned" look."""
from __future__ import annotations

import numpy as np


def box_mean(img: np.ndarray, block: int) -> np.ndarray:
    """Mean over a block x block window at every pixel, using an integral image.

    With a summed-area table S, the sum over any rectangle is
    S[y1,x1] - S[y0,x1] - S[y1,x0] + S[y0,x0]: four lookups no matter how
    big the window is. Edges are padded by replication.
    """
    if block < 1 or block % 2 == 0:
        raise ValueError("block must be a positive odd number")
    r = block // 2
    p = np.pad(img.astype(np.float64), r + 1, mode="edge")
    s = p.cumsum(0).cumsum(1)
    h, w = img.shape
    y0, x0 = np.arange(h)[:, None], np.arange(w)[None, :]
    y1, x1 = y0 + block, x0 + block
    total = s[y1, x1] - s[y0, x1] - s[y1, x0] + s[y0, x0]
    return (total / (block * block)).astype(np.float32)


def threshold_local(img: np.ndarray, block: int = 31, offset: float = 10.0) -> np.ndarray:
    """A pixel becomes white when it is brighter than (local mean - offset).

    One global cutoff fails when lighting is uneven: the shadowed side of the
    page is darker than the ink on the bright side. Comparing each pixel with
    its own neighbourhood removes that. The offset keeps flat paper white
    instead of turning sensor noise into speckles.
    """
    return img > (box_mean(img, block) - offset)


def otsu(img: np.ndarray) -> float:
    """Global threshold that maximises the between-class variance (Otsu, 1979).
    Here as the baseline that local thresholding beats under uneven light."""
    hist, edges = np.histogram(img.ravel(), bins=256, range=(0, 256))
    p = hist / hist.sum()
    w = np.cumsum(p)
    mu = np.cumsum(p * np.arange(256))
    with np.errstate(divide="ignore", invalid="ignore"):
        between = (mu[-1] * w - mu) ** 2 / (w * (1 - w))
    return float(edges[int(np.nanargmax(between))])
