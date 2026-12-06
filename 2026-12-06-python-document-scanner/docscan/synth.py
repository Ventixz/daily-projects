"""Synthetic "phone photos" of a document, with known corner positions.

These give the tests and the demo exact ground truth: a text page is
rendered, projected into a photo of a table with uneven lighting and noise,
and the true corner coordinates are returned with it.
"""
from __future__ import annotations

import numpy as np
from PIL import Image, ImageDraw, ImageFont

from . import filters, warp

LOREM = (
    "A document scanner finds the page in a photo and flattens it. First it looks for "
    "edges, then for the biggest outline with four corners, then it solves for the "
    "perspective transform that maps those corners onto a rectangle. Finally a local "
    "threshold turns uneven lighting into clean black text on white paper."
).split()


def _font(size: int):
    for name in ("DejaVuSans.ttf", "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf"):
        try:
            return ImageFont.truetype(name, size)
        except OSError:
            pass
    return ImageFont.load_default(size=size)


def render_page(width: int = 850, height: int = 1100, seed: int = 0) -> np.ndarray:
    """A white page with a title, wrapped paragraphs and a box. Grayscale float32 0..255."""
    rng = np.random.default_rng(seed)
    im = Image.new("L", (width, height), 245)
    d = ImageDraw.Draw(im)
    m = width // 12
    d.text((m, m), "Scanned Notes", fill=20, font=_font(width // 14))
    body = _font(width // 40)
    line_h = int(width / 40 * 1.6)
    y = m + width // 8
    para = 0
    while y < height - 3 * m:
        words = list(rng.permutation(LOREM))
        line, x_end = [], width - m
        for wd in words:
            trial = " ".join(line + [wd])
            if d.textlength(trial, font=body) > x_end - m:
                d.text((m, y), " ".join(line), fill=25, font=body)
                y += line_h
                line = [wd]
                if y >= height - 3 * m:
                    break
            else:
                line.append(wd)
        para += 1
        y += line_h
        if para == 2:
            d.rectangle([m, y, width - m, y + 2 * line_h], outline=40, width=3)
            d.text((m + 12, y + line_h // 2), "boxed figure", fill=40, font=body)
            y += 3 * line_h
    return np.asarray(im, dtype=np.float32)


def camera_corners(
    rng: np.random.Generator,
    size: tuple[int, int],
    page_aspect: float,
    focal: float | None = None,
    max_tilt: float = 35.0,
    max_spin: float = 25.0,
) -> np.ndarray:
    """Corners of a real pinhole projection of a flat page.

    The page (width/height = page_aspect) is rotated in 3-D (tilted about
    x and y, spun about z), pushed in front of the camera and projected with
    focal length `focal` around the image centre. The default, 0.8 x the
    longer image side, is a phone's main camera (26 mm equivalent on a 4:3
    sensor is about 0.75). Resamples until the page is in frame.
    """
    h, w = size
    f = focal if focal is not None else 0.8 * max(h, w)
    c = np.array([(w - 1) / 2, (h - 1) / 2])
    margin = 0.03 * min(h, w)
    ph = 1.0
    pw = page_aspect
    base = np.array([[-pw / 2, -ph / 2, 0], [pw / 2, -ph / 2, 0], [pw / 2, ph / 2, 0], [-pw / 2, ph / 2, 0]])
    while True:
        ax, ay = np.radians(rng.uniform(-max_tilt, max_tilt, 2))
        az = np.radians(rng.uniform(-max_spin, max_spin))
        rx = np.array([[1, 0, 0], [0, np.cos(ax), -np.sin(ax)], [0, np.sin(ax), np.cos(ax)]])
        ry = np.array([[np.cos(ay), 0, np.sin(ay)], [0, 1, 0], [-np.sin(ay), 0, np.cos(ay)]])
        rz = np.array([[np.cos(az), -np.sin(az), 0], [np.sin(az), np.cos(az), 0], [0, 0, 1]])
        # distance so the page fills ~55-80% of the frame height when head-on
        fill = rng.uniform(0.55, 0.8)
        z = f * ph / (fill * h)
        shift = np.array([rng.uniform(-0.08, 0.08) * z * w / f, rng.uniform(-0.08, 0.08) * z * h / f, z])
        pts = base @ (rz @ ry @ rx).T + shift
        if (pts[:, 2] <= 0.1 * z).any():
            continue
        img = f * pts[:, :2] / pts[:, 2:3] + c
        if (img.min(axis=0) >= margin).all() and (img.max(axis=0) <= [w - margin, h - margin]).all():
            return img


def make_photo(
    seed: int = 0,
    size: tuple[int, int] = (900, 1200),
    corners: np.ndarray | None = None,
    page: np.ndarray | None = None,
    clutter: bool = True,
    camera: bool = True,
) -> tuple[np.ndarray, np.ndarray]:
    """Return (rgb photo float32 0..255, true corners tl,tr,br,bl as (x, y)).

    `size` is (height, width). Without explicit corners the page is placed by
    a random pinhole-camera pose (`camera=True`), or as an arbitrary skewed
    quad (`camera=False`), which no real camera would produce.
    """
    rng = np.random.default_rng(seed)
    h, w = size
    if page is None:
        page = render_page(seed=seed)
    ph, pw = page.shape
    if corners is None and camera:
        corners = camera_corners(rng, size, pw / ph)
    elif corners is None:  # an arbitrary quad: tilted and skewed, not a true camera view
        margin = 0.03 * min(h, w)
        while True:  # resample until the whole page is in frame
            cx, cy = w / 2 + rng.uniform(-0.05, 0.05) * w, h / 2 + rng.uniform(-0.05, 0.05) * h
            half_h = h * rng.uniform(0.3, 0.4)
            half_w = half_h * pw / ph
            base = np.array([[-half_w, -half_h], [half_w, -half_h], [half_w, half_h], [-half_w, half_h]])
            ang = np.radians(rng.uniform(-25, 25))
            rot = np.array([[np.cos(ang), -np.sin(ang)], [np.sin(ang), np.cos(ang)]])
            base = base @ rot.T
            base += rng.uniform(-0.07, 0.07, size=(4, 2)) * np.array([w, h])  # skew
            corners = base + [cx, cy]
            if (corners.min(axis=0) >= margin).all() and (corners.max(axis=0) <= [w - margin, h - margin]).all():
                break
    corners = np.asarray(corners, dtype=np.float64)

    # table: brown, with low-frequency blotches and a wood-ish grain
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    blot = filters.gaussian_blur(rng.normal(0, 1, (h // 8, w // 8)).astype(np.float32), 3)
    blot = np.asarray(Image.fromarray(blot, mode="F").resize((w, h), Image.Resampling.BILINEAR))
    grain = 6 * np.sin(xx / 7.0 + 3 * np.sin(yy / 90.0))
    table = 70 + 25 * blot / (np.abs(blot).max() + 1e-6) + grain
    tint = np.array([1.25, 0.95, 0.7], dtype=np.float32)

    # project the page: photo pixel -> page coords through the inverse homography
    src = np.array([[0, 0], [pw - 1, 0], [pw - 1, ph - 1], [0, ph - 1]], dtype=np.float64)
    hmat = warp.homography(src, corners)
    projected = warp.warp_perspective(page, hmat, (h, w), fill=-1.0)
    mask = projected >= 0
    # soften the page border by one pixel the way a lens would
    soft = filters.gaussian_blur(mask.astype(np.float32), 0.7)
    paper = np.where(mask, projected, 240.0)[..., None] * np.array([1.0, 0.99, 0.96], dtype=np.float32)
    rgb = soft[..., None] * paper + (1 - soft[..., None]) * (table[..., None] * tint)

    if clutter:  # a pen lying on the table, away from the page
        pen = Image.new("L", (w, h), 0)
        pd = ImageDraw.Draw(pen)
        x0 = rng.uniform(0.02, 0.08) * w
        pd.line([(x0, h * 0.15), (x0 + w * 0.05, h * 0.5)], fill=255, width=max(6, w // 90))
        pm = np.asarray(pen, dtype=np.float32)[..., None] / 255
        pm = pm * (1 - mask[..., None])
        rgb = rgb * (1 - pm) + pm * np.array([30, 40, 120], dtype=np.float32)

    # lighting: a linear gradient plus a soft shadow blob, then sensor noise
    gx, gy = rng.uniform(-1, 1, 2)
    light = 1.0 - 0.28 * ((gx * (xx / w - 0.5) + gy * (yy / h - 0.5)) + 0.5)
    sx, sy = rng.uniform(0.3, 0.7) * w, rng.uniform(0.3, 0.7) * h
    light -= 0.15 * np.exp(-(((xx - sx) / (0.25 * w)) ** 2 + ((yy - sy) / (0.25 * h)) ** 2))
    rgb = rgb * light[..., None] + rng.normal(0, 3.0, rgb.shape)
    return np.clip(rgb, 0, 255).astype(np.float32), corners
