"""A made-up world to photograph: thousands of coloured shapes painted on the inside of a sphere."""

import sys
from functools import lru_cache
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
sys.path[:0] = [str(ROOT), str(ROOT / "tools")]

from pano.camera import Camera  # noqa: E402
from shoot import aim, shoot  # noqa: E402

SIZE = (480, 360)


@lru_cache
def sphere(seed=0, width=3000):
    rng = np.random.default_rng(seed)
    height = width // 2
    image = Image.new("RGB", (width, height), (120, 130, 140))
    draw = ImageDraw.Draw(image)
    for k in range(5000):
        size = rng.uniform(5, 110 if k < 800 else 32)
        x, y = rng.uniform(0, width), rng.uniform(0, height)
        stretch = 1 / max(np.cos((y / height - 0.5) * np.pi), 0.1)
        angles = np.sort(rng.uniform(0, 2 * np.pi, rng.integers(3, 7)))
        shape = np.stack([x + size * stretch * np.cos(angles), y + size * np.sin(angles)], axis=1)
        colour = tuple(int(c) for c in rng.integers(25, 205, 3))
        for turn in (-width, 0, width):       # shapes at the left edge continue at the right edge
            draw.polygon([tuple(p) for p in shape + [turn, 0]], fill=colour)
    return np.asarray(image, np.float32) / 255


def focal(degrees, size=SIZE):
    return size[0] / 2 / np.tan(np.radians(degrees / 2))


def take(angles, fov=55, seed=0, size=SIZE, exposures=None, **options):
    """Returns (photos, the cameras that took them)."""
    cameras = [Camera(focal(fov, size), aim(*a)) for a in angles]
    exposures = exposures or [1.0] * len(cameras)
    return [shoot(sphere(seed), c, size, e, seed=k, **options)
            for k, (c, e) in enumerate(zip(cameras, exposures))], cameras


def turn_between(a, b):
    """Angle in degrees of the rotation between two rotations."""
    return np.degrees(np.arccos(np.clip((np.trace(a @ b.T) - 1) / 2, -1, 1)))


def worst_turn(found, real):
    """Largest error in how any two cameras are turned to each other. The world itself may be turned."""
    return max(turn_between(found[i].R @ found[j].R.T, real[i].R @ real[j].R.T)
               for i in range(len(real)) for j in range(i))
