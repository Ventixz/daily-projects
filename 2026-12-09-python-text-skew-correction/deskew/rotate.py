"""Rotate a grayscale image by any angle with bilinear interpolation (numpy only).

This replaces ``cv2.getRotationMatrix2D`` + ``cv2.warpAffine`` in the tutorial.
"""

from __future__ import annotations

import math

import numpy as np


def rotate(img: np.ndarray, angle: float, expand: bool = True, fill: int = 255) -> np.ndarray:
    """Rotate ``img`` counter-clockwise (as seen on screen) by ``angle`` degrees.

    Uses inverse mapping: for every *output* pixel, work out where it came from
    in the input and sample there. Mapping input pixels forward would leave holes
    in the output, because a rotated grid doesn't land on integer pixels.

    With ``expand=True`` the canvas grows to fit the whole rotated image, so no
    corners get cut off. The tutorial keeps the original size (``warpAffine``
    with ``(w, h)``), which clips the corners of the page.
    """
    if img.ndim != 2:
        raise ValueError("expected a 2-D grayscale image")
    h, w = img.shape
    a = math.radians(angle)
    c, s = math.cos(a), math.sin(a)

    if expand:
        # Round away float noise before ceil, or 90° turns gain a pixel.
        out_w = int(math.ceil(round(abs(w * c) + abs(h * s), 6)))
        out_h = int(math.ceil(round(abs(w * s) + abs(h * c), 6)))
    else:
        out_w, out_h = w, h

    # Pixel centres sit at integer coordinates, so an image spans
    # [-0.5, w - 0.5] and its centre is at ((w - 1) / 2, (h - 1) / 2).
    cx_in, cy_in = (w - 1) / 2, (h - 1) / 2
    cx_out, cy_out = (out_w - 1) / 2, (out_h - 1) / 2

    ys, xs = np.mgrid[0:out_h, 0:out_w].astype(np.float64)
    dx, dy = xs - cx_out, ys - cy_out
    # Forward, a CCW turn on screen (y down) is x' = c·x + s·y, y' = -s·x + c·y.
    # Its inverse is the transpose:
    src_x = c * dx - s * dy + cx_in
    src_y = s * dx + c * dy + cy_in

    return _bilinear(img, src_x, src_y, fill)


def _bilinear(img: np.ndarray, x: np.ndarray, y: np.ndarray, fill: int) -> np.ndarray:
    h, w = img.shape
    # Pad by one pixel of fill, so samples just outside blend into the
    # background instead of smearing the edge pixels outward.
    padded = np.pad(img.astype(np.float64), 1, constant_values=fill)
    xp, yp = x + 1, y + 1
    inside = (xp >= 0) & (xp <= w + 1) & (yp >= 0) & (yp <= h + 1)

    x0 = np.clip(np.floor(xp).astype(np.intp), 0, w)
    y0 = np.clip(np.floor(yp).astype(np.intp), 0, h)
    fx = np.clip(xp - x0, 0.0, 1.0)
    fy = np.clip(yp - y0, 0.0, 1.0)

    top = padded[y0, x0] * (1 - fx) + padded[y0, x0 + 1] * fx
    bot = padded[y0 + 1, x0] * (1 - fx) + padded[y0 + 1, x0 + 1] * fx
    out = top * (1 - fy) + bot * fy
    out[~inside] = fill
    return np.clip(np.rint(out), 0, 255).astype(np.uint8)
