"""The whole pipeline: photo in, flat page out."""

import numpy as np
from PIL import Image

from . import detect
from . import geometry as geo
from . import image as im

WORK_SIZE = 500          # short side of the image the detector sees
MAX_OUTPUT = 60_000_000  # pixels
ASPECTS = {"a4": 210 / 297, "letter": 8.5 / 11, "legal": 8.5 / 14}


class ScanError(Exception):
    pass


def locate(rgb):
    """Corners of the page in full-resolution pixels."""
    h, w = rgb.shape[:2]
    if min(h, w) < 32:
        raise ScanError("the image is too small")
    scale = min(1.0, WORK_SIZE / min(h, w))
    size = max(1, round(w * scale)), max(1, round(h * scale))
    small = np.asarray(Image.fromarray(rgb).resize(size, Image.Resampling.BOX))
    quad = detect.find_document(im.to_gray(small))
    if quad is None:
        raise ScanError("no four-cornered page found; give the corners with --corners")
    # Pixel centres are integers, so pixel 0 covers -0.5..0.5: hence the halves.
    return (quad + 0.5) * [w / size[0], h / size[1]] - 0.5


def output_size(quad, image_size, aspect="auto"):
    """(width, height) that keeps the photo's detail and the page's real proportions."""
    top, right, bottom, left = geo.side_lengths(quad)
    w, h = max(top, bottom), max(left, right)
    if aspect == "auto":
        ratio = geo.true_aspect(quad, image_size) or w / h
    else:
        ratio = ASPECTS[aspect]
        if w > h:
            ratio = 1 / ratio
    # Only ever stretch the short-changed side, so no detail is thrown away.
    w, h = max(w, h * ratio), max(h, w / ratio)
    shrink = min(1.0, (MAX_OUTPUT / (w * h)) ** 0.5)
    return max(1, round(w * shrink)), max(1, round(h * shrink))


def warp(rgb, quad, size):
    """Look up every output pixel in the photo (never the other way: that leaves holes)."""
    w, h = size
    target = [[-0.5, -0.5], [w - 0.5, -0.5], [w - 0.5, h - 0.5], [-0.5, h - 0.5]]
    back = geo.homography(target, quad)
    out = np.empty((h, w) + rgb.shape[2:], np.uint8)
    xs = np.arange(w)
    for y0 in range(0, h, 256):  # in strips, to bound memory
        gx, gy = np.meshgrid(xs, np.arange(y0, min(y0 + 256, h)))
        p = geo.apply_homography(back, np.stack([gx, gy], axis=-1))
        out[y0:y0 + 256] = np.rint(im.bilinear(rgb, p[..., 0], p[..., 1]))
    return out


def clean(page, mode):
    if mode == "color":
        return page
    gray = im.to_gray(page)
    if mode == "gray":
        return np.rint(gray).astype(np.uint8)
    # The window must span several strokes, so it grows with the page.
    bw = im.adaptive_threshold(im.gaussian_blur(gray, 0.6), max(5, min(gray.shape) // 40), 0.2)
    # The outermost pixels are part paper, part desk, and would leave a dashed frame.
    ring = max(1, min(gray.shape) // 250)
    bw[:ring] = bw[-ring:] = 255
    bw[:, :ring] = bw[:, -ring:] = 255
    return bw


def scan(rgb, mode="bw", corners=None, aspect="auto"):
    """Returns (page, corners)."""
    h, w = rgb.shape[:2]
    if corners is None:
        quad = locate(rgb)
    else:
        quad = np.asarray(corners, float)
        if quad.shape != (4, 2) or not np.isfinite(quad).all():
            raise ScanError("need four finite corners")
        quad = geo.order_corners(quad)
        if not geo.is_convex_quad(quad):
            raise ScanError("the corners don't form a convex four-sided shape")
        if (quad < -1).any() or (quad > [w, h]).any():
            raise ScanError(f"the corners must lie inside the {w}x{h} image")
    page = warp(rgb, quad, output_size(quad, (w, h), aspect))
    return clean(page, mode), quad
