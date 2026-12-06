"""Perspective transforms: solve a homography from 4 point pairs and warp an
image with it, sampling with bilinear interpolation."""
from __future__ import annotations

import numpy as np


def homography(src: np.ndarray, dst: np.ndarray) -> np.ndarray:
    """3x3 H with H @ [x, y, 1] ~ [u, v, 1] for each pair (src -> dst).

    Fix H[2,2] = 1, which leaves 8 unknowns. Each pair gives two linear
    equations:
        u = (h0 x + h1 y + h2) / (h6 x + h7 y + 1)
        v = (h3 x + h4 y + h5) / (h6 x + h7 y + 1)
    Multiply out the denominator and solve the 8x8 system.
    """
    src = np.asarray(src, dtype=np.float64)
    dst = np.asarray(dst, dtype=np.float64)
    if src.shape != (4, 2) or dst.shape != (4, 2):
        raise ValueError("need exactly 4 point pairs")
    a = np.zeros((8, 8))
    b = np.zeros(8)
    for i, ((x, y), (u, v)) in enumerate(zip(src, dst)):
        a[2 * i] = [x, y, 1, 0, 0, 0, -u * x, -u * y]
        a[2 * i + 1] = [0, 0, 0, x, y, 1, -v * x, -v * y]
        b[2 * i], b[2 * i + 1] = u, v
    try:
        h = np.linalg.solve(a, b)
    except np.linalg.LinAlgError as e:
        raise ValueError("degenerate points (three are collinear)") from e
    return np.append(h, 1.0).reshape(3, 3)


def apply_homography(h: np.ndarray, pts: np.ndarray) -> np.ndarray:
    pts = np.asarray(pts, dtype=np.float64)
    hom = np.hstack([pts, np.ones((len(pts), 1))]) @ h.T
    return hom[:, :2] / hom[:, 2:3]


def bilinear_sample(img: np.ndarray, x: np.ndarray, y: np.ndarray, fill: float = 0.0) -> np.ndarray:
    """Sample img (H, W) or (H, W, C) at float coords. Outside the image -> fill."""
    h, w = img.shape[:2]
    inside = (x >= 0) & (x <= w - 1) & (y >= 0) & (y <= h - 1)
    xc = np.clip(x, 0, w - 1)
    yc = np.clip(y, 0, h - 1)
    x0 = np.minimum(np.floor(xc).astype(np.int64), w - 2) if w > 1 else np.zeros_like(xc, dtype=np.int64)
    y0 = np.minimum(np.floor(yc).astype(np.int64), h - 2) if h > 1 else np.zeros_like(yc, dtype=np.int64)
    x1 = np.minimum(x0 + 1, w - 1)
    y1 = np.minimum(y0 + 1, h - 1)
    fx = (xc - x0).astype(np.float32)
    fy = (yc - y0).astype(np.float32)
    if img.ndim == 3:
        fx, fy, inside_ = fx[..., None], fy[..., None], inside[..., None]
    else:
        inside_ = inside
    top = img[y0, x0] * (1 - fx) + img[y0, x1] * fx
    bot = img[y1, x0] * (1 - fx) + img[y1, x1] * fx
    out = top * (1 - fy) + bot * fy
    return np.where(inside_, out, fill).astype(np.float32)


def warp_perspective(img: np.ndarray, h: np.ndarray, out_shape: tuple[int, int], fill: float = 0.0) -> np.ndarray:
    """Warp so that output pixel (u, v) shows input point H^-1 (u, v).

    Map backwards (output -> input) so every output pixel gets exactly one
    value: no holes, and no pixel written twice.
    """
    oh, ow = out_shape
    hinv = np.linalg.inv(h)
    v, u = np.mgrid[0:oh, 0:ow].astype(np.float64)
    den = hinv[2, 0] * u + hinv[2, 1] * v + hinv[2, 2]
    x = (hinv[0, 0] * u + hinv[0, 1] * v + hinv[0, 2]) / den
    y = (hinv[1, 0] * u + hinv[1, 1] * v + hinv[1, 2]) / den
    return bilinear_sample(img.astype(np.float32), x, y, fill)


def output_size(corners: np.ndarray) -> tuple[int, int]:
    """(height, width) of the flat page: the longer of each pair of opposite sides.
    This is the tutorial's rule, plus one: corners are pixel centres, so a
    side from x=0 to x=399 spans 400 pixels, not 399."""
    tl, tr, br, bl = corners
    w = max(np.linalg.norm(tr - tl), np.linalg.norm(br - bl))
    hgt = max(np.linalg.norm(bl - tl), np.linalg.norm(br - tr))
    return int(round(hgt)) + 1, int(round(w)) + 1


PRIOR_FOCAL = 0.8  # x longer image side: a phone main camera (26 mm equiv. on 4:3 ~ 0.75)


def _aspect_with_focal(n2: np.ndarray, n3: np.ndarray, f: float) -> float:
    q = np.array([1 / (f * f), 1 / (f * f), 1.0])
    return float(np.sqrt(np.sum(q * n2 * n2) / np.sum(q * n3 * n3)))


def _directions(corners: np.ndarray, centre: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """Zhang's n2, n3: images of the page's two 3-D side directions."""
    tl, tr, br, bl = (np.append(p - centre, 1.0) for p in np.asarray(corners, dtype=np.float64))
    m1, m2, m3, m4 = tl, tr, bl, br  # Zhang's labelling
    k2 = np.dot(np.cross(m1, m4), m3) / np.dot(np.cross(m2, m4), m3)
    k3 = np.dot(np.cross(m1, m4), m2) / np.dot(np.cross(m3, m4), m2)
    return k2 * m2 - m1, k3 * m3 - m1


def _focal_sq(n2: np.ndarray, n3: np.ndarray) -> float:
    den = n2[2] * n3[2]
    if abs(den) < 1e-12:
        return -1.0
    return float(-(n2[0] * n3[0] + n2[1] * n3[1]) / den)


def true_aspect(
    corners: np.ndarray,
    image_shape: tuple[int, int],
    focal: float | None = None,
    jitter: float = 0.5,
    max_spread: float = 0.1,
) -> tuple[float, float, bool]:
    """Estimate the real width/height ratio of a photographed rectangle.

    Zhang & He, "Whiteboard scanning and image enhancement" (2007). Assume
    a pinhole camera with square pixels and its principal point at the
    image centre. The four corners then fix the focal length f, and with f
    the ratio of the rectangle's two side directions (back-projected into 3D)
    gives the real aspect ratio.

    f is only measurable when *both* pairs of opposite sides converge. If the
    page is tilted about one axis only, one pair is almost parallel, the
    formula divides by almost zero, and f is mostly noise, though sometimes
    plausible-looking noise. So the estimate is tested: move the corners by
    `jitter` px (16 fixed random patterns) and recompute. If f moves by more
    than `max_spread` (relative), or leaves [0.4, 2.0] x the longer image
    side, use `focal`, or a typical phone value, instead.
    Returns (ratio, f_used, f_was_estimated).
    """
    h, w = image_shape[:2]
    centre = np.array([(w - 1) / 2, (h - 1) / 2])
    corners = np.asarray(corners, dtype=np.float64)
    n2, n3 = _directions(corners, centre)
    longest = max(h, w)
    f2 = _focal_sq(n2, n3)
    if f2 > 0 and 0.4 * longest <= np.sqrt(f2) <= 2.0 * longest:
        rng = np.random.default_rng(0)
        trials = []
        for _ in range(16):
            t2 = _focal_sq(*_directions(corners + rng.normal(0, jitter, corners.shape), centre))
            trials.append(np.sqrt(t2) if t2 > 0 else np.inf)
        f = float(np.sqrt(f2))
        if np.max(np.abs(np.array(trials) - f)) <= max_spread * f:
            return _aspect_with_focal(n2, n3, f), f, True
    f = focal if focal is not None else PRIOR_FOCAL * longest
    return _aspect_with_focal(n2, n3, f), f, False


def rectified_size(
    corners: np.ndarray, image_shape: tuple[int, int], focal: float | None = None
) -> tuple[int, int]:
    """(height, width) with the real aspect ratio, keeping the longer measured
    height from the tutorial's rule so the resolution stays about the same."""
    ratio, _, _ = true_aspect(corners, image_shape, focal)
    oh, _ = output_size(corners)
    return oh, max(1, int(round(oh * ratio)))


def four_point_transform(img: np.ndarray, corners: np.ndarray, size: tuple[int, int] | None = None) -> np.ndarray:
    """Flatten the quad `corners` (tl, tr, br, bl) of `img` into a rectangle.
    `size` is (height, width); by default the tutorial's max-of-sides rule."""
    oh, ow = size if size is not None else output_size(corners)
    dst = np.array([[0, 0], [ow - 1, 0], [ow - 1, oh - 1], [0, oh - 1]], dtype=np.float64)
    h = homography(corners, dst)
    return warp_perspective(img, h, (oh, ow))
