"""Make synthetic skewed text pages with known angles, for tests and demos."""

from __future__ import annotations

import numpy as np
from PIL import Image, ImageDraw, ImageFont

LOREM = [
    "The quick brown fox jumps over the lazy dog.",
    "Pack my box with five dozen liquor jugs.",
    "Sphinx of black quartz, judge my vow.",
    "How vexingly quick daft zebras jump!",
    "Bright vixens jump; dozy fowl quack.",
    "Jackdaws love my big sphinx of quartz.",
]


def text_page(lines: list[str] | None = None, size: int = 22, margin: int = 30,
              line_gap: float = 1.6) -> np.ndarray:
    """Render dark text on a white page and return it as a uint8 array."""
    lines = LOREM if lines is None else lines
    font = ImageFont.load_default(size=size)
    widths = [font.getbbox(t)[2] for t in lines]
    step = int(size * line_gap)
    w = max(widths) + 2 * margin
    h = step * len(lines) + 2 * margin
    img = Image.new("L", (w, h), 255)
    draw = ImageDraw.Draw(img)
    for i, t in enumerate(lines):
        draw.text((margin, margin + i * step), t, fill=0, font=font)
    return np.asarray(img)


def skewed(page: np.ndarray, angle: float, pad: int = 20) -> np.ndarray:
    """Rotate with Pillow (an implementation independent of ours) by ``angle``.

    Pillow's ``rotate`` is counter-clockwise for positive angles, which matches
    this package's convention.
    """
    img = Image.fromarray(page).rotate(angle, resample=Image.BICUBIC, expand=True,
                                       fillcolor=255)
    out = np.asarray(img)
    return np.pad(out, pad, constant_values=255)


def add_speckle(img: np.ndarray, count: int, seed: int = 0) -> np.ndarray:
    """Sprinkle ``count`` 2×2 black specks at random spots, like scanner dust."""
    rng = np.random.default_rng(seed)
    out = img.copy()
    h, w = out.shape
    for _ in range(count):
        y, x = rng.integers(0, h - 2), rng.integers(0, w - 2)
        out[y:y + 2, x:x + 2] = 0
    return out
