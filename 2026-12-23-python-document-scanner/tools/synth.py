"""Photograph an imaginary page with a pinhole camera, so the right answer is known exactly.

    python tools/synth.py out/photo.jpg
"""

import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageFont

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
from docscan import geometry as geo  # noqa: E402
from docscan import image as im  # noqa: E402

TEXT = ("A homography maps one plane to another. Four points are enough to pin it "
        "down, because it has eight unknowns and each point gives two equations. ") * 9


def make_page(width=840, height=1188):
    page = Image.new("RGB", (width, height), (246, 244, 238))
    d = ImageDraw.Draw(page)
    d.text((80, 70), "Field Notes", fill=(25, 30, 60), font=ImageFont.load_default(56))
    font, y, line = ImageFont.load_default(24), 170, ""
    for word in TEXT.split():
        if d.textlength(line + word, font=font) > width - 160:
            d.text((80, y), line, fill=(40, 40, 45), font=font)
            y, line = y + 38, ""
            if y > height - 330:
                break
        line += word + " "
    d.rectangle([80, height - 270, width - 80, height - 90], outline=(170, 40, 40), width=5)
    d.line([80, height - 180, width - 80, height - 180], fill=(170, 40, 40), width=3)
    return np.asarray(page)


def camera(page_size, image_size, tilt=(25, -15, 8), focal=1.1, fill=0.75):
    """Homography from page pixels to photo pixels. Angles in degrees about x, y, z."""
    (pw, ph), (w, h) = page_size, image_size
    ax, ay, az = np.radians(tilt)
    cx, sx, cy, sy, cz, sz = (f(a) for a in (ax, ay, az) for f in (np.cos, np.sin))
    rot = (np.array([[cz, -sz, 0], [sz, cz, 0], [0, 0, 1]])
           @ np.array([[1, 0, 0], [0, cx, -sx], [0, sx, cx]])
           @ np.array([[cy, 0, sy], [0, 1, 0], [-sy, 0, cy]]))
    f = focal * max(w, h)
    k = np.array([[f, 0, (w - 1) / 2], [0, f, (h - 1) / 2], [0, 0, 1]])
    centre = np.array([[1, 0, -(pw - 1) / 2], [0, 1, -(ph - 1) / 2], [0, 0, 1]])
    outline = page_outline(page_size)

    def at(distance):
        rt = np.column_stack([rot[:, 0], rot[:, 1], [0, 0, distance]])
        return k @ rt @ centre

    # Step back until the page takes up `fill` of the frame.
    lo, hi = max(pw, ph) * 0.6, max(pw, ph) * 100
    for _ in range(60):
        mid = (lo + hi) / 2
        q = np.abs(geo.apply_homography(at(mid), outline) - [(w - 1) / 2, (h - 1) / 2])
        lo, hi = (mid, hi) if (q / [w / 2, h / 2]).max() > fill else (lo, mid)
    return at(hi)


def page_outline(size):
    w, h = size
    return np.array([[-.5, -.5], [w - .5, -.5], [w - .5, h - .5], [-.5, h - .5]])


def photograph(page, h, image_size, desk=(92, 70, 52), noise=4.0, shadow=0.45, seed=0,
               texture=10.0):
    """Returns (photo, true corners in photo pixels)."""
    rng = np.random.default_rng(seed)
    w, ht = image_size
    ph, pw = page.shape[:2]
    inv = np.linalg.inv(h)
    grain = im.gaussian_blur(rng.normal(size=(ht, w)).astype(np.float32), 3)
    grain *= texture / max(grain.std(), 1e-9)
    background = np.asarray(desk, np.float32) + grain[..., None]
    out = np.zeros((ht, w, 3), np.float32)
    gx, gy = np.meshgrid(np.arange(w), np.arange(ht))
    n = 2  # sub-samples per side: gives the page a soft, exactly placed edge
    for i in range(n * n):
        off = np.array([(i % n + .5) / n - .5, (i // n + .5) / n - .5])
        p = geo.apply_homography(inv, np.stack([gx, gy], -1) + off)
        inside = (np.abs(p - [(pw - 1) / 2, (ph - 1) / 2]) <= [pw / 2, ph / 2]).all(-1)
        out += np.where(inside[..., None], im.bilinear(page, p[..., 0], p[..., 1]), background)
    out /= n * n
    # Light falls off smoothly towards the bottom right.
    light = 1 - shadow * ((gx / w + gy / ht) / 2) ** 1.5
    out = out * light[..., None] + rng.normal(size=out.shape) * noise
    corners = geo.apply_homography(h, page_outline((pw, ph)))
    return np.clip(np.rint(out), 0, 255).astype(np.uint8), corners


if __name__ == "__main__":
    size = (1200, 1600)
    pg = make_page()
    photo, _ = photograph(pg, camera(pg.shape[1::-1], size, (32, -18, 12)), size)
    os.makedirs(os.path.dirname(sys.argv[1]) or ".", exist_ok=True)
    Image.fromarray(photo).save(sys.argv[1], quality=88)
