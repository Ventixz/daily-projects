"""The scanning pipeline: find the page outline, flatten it, optionally threshold.

Same three steps as the tutorial:
  1. edge detection on a downscaled copy (about 500 px tall),
  2. find the largest four-cornered outline,
  3. perspective-warp the full-resolution photo and apply a local threshold.
"""
from __future__ import annotations

from dataclasses import dataclass, field

import numpy as np
from PIL import Image

from . import filters, geometry, threshold, warp

DETECT_HEIGHT = 500


def to_gray(rgb: np.ndarray) -> np.ndarray:
    """ITU-R BT.601 luma, the same weights OpenCV and Pillow use."""
    if rgb.ndim == 2:
        return rgb.astype(np.float32)
    return (rgb[..., :3].astype(np.float32) @ np.array([0.299, 0.587, 0.114], dtype=np.float32))


def resize_gray(gray: np.ndarray, height: int) -> tuple[np.ndarray, float]:
    """Area-averaging downscale (Pillow BOX) to the given height. Returns (img, scale)."""
    h, w = gray.shape
    if h <= height:
        return gray.astype(np.float32), 1.0
    scale = height / h
    im = Image.fromarray(gray.astype(np.float32), mode="F")
    small = im.resize((max(1, round(w * scale)), height), Image.Resampling.BOX)
    return np.asarray(small, dtype=np.float32), scale


@dataclass
class Detection:
    corners: np.ndarray | None  # (4, 2) tl, tr, br, bl at detection scale, or None
    edges: np.ndarray
    candidates: list = field(default_factory=list)  # every quad considered, for the debug image


def find_document(
    gray_small: np.ndarray,
    min_area_frac: float = 0.10,
    canny_sigma: float = 1.4,
    canny_low: float = 0.08,
    canny_high: float = 0.2,
    refine: bool = True,
) -> Detection:
    """Find the page outline in a small grayscale image.

    The tutorial calls cv2.findContours and keeps the largest contour that
    simplifies to 4 points. Here: connected edge components, the convex hull
    of each (text inside the page can't change the hull), Douglas-Peucker down
    to four corners, then keep the biggest convex quad that covers at least
    `min_area_frac` of the frame.
    """
    edges = filters.canny(gray_small, canny_sigma, canny_low, canny_high)
    # close one-pixel gaps so a page border with a nick in it stays one component
    closed = filters.dilate(edges, 1)
    h, w = gray_small.shape
    min_area = min_area_frac * h * w
    best, best_area, cands = None, 0.0, []
    for comp in geometry.label_components(closed):
        if len(comp) < 0.5 * np.sqrt(min_area):  # can't outline a big enough page
            break  # sorted by size, so the rest are smaller still
        hull = geometry.convex_hull(comp)
        if len(hull) < 4 or geometry.polygon_area(hull) < min_area:
            continue
        quad = geometry.approx_quad(hull)
        if quad is None:
            continue
        quad = geometry.order_corners(quad)
        if not geometry.is_convex(quad):
            continue
        area = geometry.polygon_area(quad)
        # a quad must fit its hull well, or the outline wasn't really four-sided
        if area < 0.9 * geometry.polygon_area(hull) or area < min_area:
            continue
        if refine:
            # refine against the raw (undilated) edge pixels of this component
            raw = comp[edges[comp[:, 1], comp[:, 0]]]
            quad = geometry.order_corners(geometry.refine_quad_iter(quad, raw))
        cands.append(quad)
        if area > best_area:
            best, best_area = quad, area
    return Detection(best, edges, cands)


@dataclass
class ScanResult:
    found: bool
    corners: np.ndarray  # (4, 2) in full-resolution pixel coords
    page: np.ndarray  # flattened page, same channels as the input (float32 0..255)
    bw: np.ndarray  # thresholded page, bool (True = white)
    detection: Detection
    scale: float
    aspect: float  # width / height of the output page
    focal: float | None  # focal length used for the aspect, in px (None with aspect="sides")
    focal_estimated: bool  # True if the focal length was measured from the corners


def scan(
    image: np.ndarray,
    block: int | None = None,
    offset: float = 10.0,
    aspect: str = "true",
    focal: float | None = None,
    crop: float = 0.01,
    **detect_kwargs,
) -> ScanResult:
    """Scan an RGB or grayscale photo (numpy array, 0..255).

    aspect="true" recovers the page's real proportions from the perspective
    (see warp.true_aspect). aspect="sides" uses the tutorial's rule, the
    longer of each pair of opposite sides, which stretches tilted pages.
    `focal` (px) is used when the corners alone can't give the focal length.
    `crop` trims that fraction of each edge of the output, where a pixel or
    two of the table usually bleeds in.

    If no page is found, the whole frame is used and `found` is False, so
    the caller still gets output instead of an error.
    """
    if aspect not in ("true", "sides"):
        raise ValueError("aspect must be 'true' or 'sides'")
    img = np.asarray(image, dtype=np.float32)
    gray = to_gray(img)
    small, scale = resize_gray(gray, DETECT_HEIGHT)
    det = find_document(small, **detect_kwargs)
    h, w = gray.shape
    if det.corners is None:
        corners = np.array([[0, 0], [w - 1, 0], [w - 1, h - 1], [0, h - 1]], dtype=np.float64)
        found = False
    else:
        # pixel centres: small (x+0.5)/scale - 0.5 maps back to full-res centres
        corners = (det.corners + 0.5) / scale - 0.5
        found = True
    if aspect == "true" and found:
        ratio, f_used, f_est = warp.true_aspect(corners, gray.shape, focal)
        oh = warp.output_size(corners)[0]
        size = (oh, max(1, int(round(oh * ratio))))
    else:
        size, f_used, f_est = warp.output_size(corners), None, False
    page = warp.four_point_transform(img, corners, size)
    if crop > 0 and found:
        m = int(round(crop * min(page.shape[:2])))
        if m > 0:
            page = page[m:-m, m:-m]
    page_gray = to_gray(page)
    if block is None:
        # about 1/25 of the page's short side, odd, so it spans a few letters
        block = max(11, int(min(page_gray.shape) / 25) | 1)
    bw = threshold.threshold_local(page_gray, block, offset)
    return ScanResult(found, corners, page, bw, det, scale, page.shape[1] / page.shape[0], f_used, f_est)
