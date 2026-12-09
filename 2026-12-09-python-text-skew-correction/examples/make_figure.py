"""Build docs/before_after.png and the sample inputs in examples/.

Run from the project folder:  python examples/make_figure.py
"""

from __future__ import annotations

import pathlib
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from deskew import binarize, deskew, detect_skew, min_area_rect  # noqa: E402
from deskew.binarize import row_extremes  # noqa: E402
from deskew.synth import skewed, text_page  # noqa: E402


def panel(gray: np.ndarray, title: str, box=None) -> Image.Image:
    img = Image.fromarray(gray).convert("RGB")
    if box is not None:
        ImageDraw.Draw(img).polygon([tuple(p) for p in box], outline=(220, 40, 40), width=2)
    font = ImageFont.load_default(size=18)
    out = Image.new("RGB", (img.width, img.height + 34), "white")
    out.paste(img, (0, 34))
    ImageDraw.Draw(out).text((8, 7), title, fill=(30, 30, 30), font=font)
    return out


def main() -> None:
    page = text_page()
    clean = skewed(page, 7.0)
    dusty = clean.copy()
    dusty[4:8, 4:8] = 0          # one speck of scanner dust in the corner

    Image.fromarray(clean).save(ROOT / "examples" / "skewed.png")
    Image.fromarray(dusty).save(ROOT / "examples" / "skewed_dusty.png")

    box_clean = min_area_rect(row_extremes(binarize(clean))).corners()
    box_dusty = min_area_rect(row_extremes(binarize(dusty))).corners()
    fixed, angle = deskew(dusty, method="profile")

    panels = [
        panel(clean, f"input, 7.0° CCW · rect says {detect_skew(clean, 'rect'):+.2f}°", box_clean),
        panel(dusty, f"+1 speck of dust · rect says {detect_skew(dusty, 'rect'):+.2f}°", box_dusty),
        panel(fixed, f"profile says {angle:+.2f}° · straightened"),
    ]
    w = max(p.width for p in panels)
    h = sum(p.height for p in panels) + 12 * (len(panels) - 1)
    sheet = Image.new("RGB", (w, h), "white")
    y = 0
    for p in panels:
        sheet.paste(p, (0, y))
        y += p.height + 12
    out = ROOT / "docs" / "before_after.png"
    sheet.save(out, optimize=True)
    print(f"wrote {out.relative_to(ROOT)} ({w}x{h})")


if __name__ == "__main__":
    main()
