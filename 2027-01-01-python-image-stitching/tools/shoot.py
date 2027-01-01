"""Takes made-up photos inside a 360-degree picture, so that the right answer is known.

    python tools/shoot.py sphere.jpg folder --count 12 --fov 50
"""

import argparse
import sys
from pathlib import Path

import numpy as np
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parent.parent))
from pano.camera import Camera, rotation  # noqa: E402
from pano.image import sample, to_linear, to_srgb  # noqa: E402


def aim(yaw, pitch=0.0, roll=0.0):
    """Camera rotation in degrees: right, up, clockwise."""
    yaw, pitch, roll = np.radians([yaw, pitch, roll])
    return rotation([0, 0, -roll]) @ rotation([-pitch, 0, 0]) @ rotation([0, -yaw, 0])


def shoot(sphere, camera, size, exposure=1.0, vignette=0.0, noise=0.0, seed=0):
    """A photo of `size` (width, height). Each pixel is the average of 2 x 2 looks."""
    w, h = size
    x, y = np.meshgrid((np.arange(2 * w) + 0.5) / 2 - w / 2, (np.arange(2 * h) + 0.5) / 2 - h / 2)
    d = np.stack([x / camera.f, y / camera.f, np.ones_like(x)], axis=-1) @ camera.R
    rows, columns = sphere.shape[:2]
    u = (np.arctan2(d[..., 0], d[..., 2]) / (2 * np.pi) + 0.5) * columns - 0.5
    v = (np.arctan2(d[..., 1], np.hypot(d[..., 0], d[..., 2])) / np.pi + 0.5) * rows - 0.5
    # one extra column on both sides, so that the picture has no edge there
    around = np.concatenate([sphere[:, -1:], sphere, sphere[:, :1]], axis=1)
    light = to_linear(sample(around, u + 1, v)).reshape(h, 2, w, 2, 3).mean(axis=(1, 3))
    r2 = (x[::2, ::2] ** 2 + y[::2, ::2] ** 2) / (w * w + h * h) * 4
    photo = to_srgb(light * exposure * (1 - vignette * r2)[..., None])
    photo = photo + np.random.default_rng(seed).normal(0, noise, photo.shape) if noise else photo
    return np.round(np.clip(photo, 0, 1) * 255).astype(np.uint8)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("sphere", type=Path)
    p.add_argument("folder", type=Path)
    p.add_argument("--count", type=int, default=12)
    p.add_argument("--fov", type=float, default=50, help="width of one photo in degrees")
    p.add_argument("--arc", type=float, default=360, help="degrees covered by the centres")
    p.add_argument("--rows", type=float, nargs="+", default=[0], help="how far up each row looks")
    p.add_argument("--size", type=int, nargs=2, default=(1200, 900))
    p.add_argument("--shake", type=float, default=2, help="random degrees added to every angle")
    p.add_argument("--seed", type=int, default=1)
    a = p.parse_args()
    sphere = np.asarray(Image.open(a.sphere).convert("RGB"), np.float32) / 255
    rng = np.random.default_rng(a.seed)
    f = a.size[0] / 2 / np.tan(np.radians(a.fov / 2))
    a.folder.mkdir(parents=True, exist_ok=True)
    shots = [(yaw, pitch) for pitch in a.rows for yaw in np.arange(a.count) * a.arc / a.count]
    names = rng.permutation(len(shots))         # no help from the file names
    for name, (yaw, pitch) in zip(names, shots):
        angles = np.array([yaw, pitch, 0]) + rng.normal(0, a.shake, 3)
        photo = shoot(sphere, Camera(f, aim(*angles)), a.size, 2 ** rng.normal(0, 0.3), 0.3, 0.01, int(name))
        Image.fromarray(photo).save(a.folder / f"{name:02d}.jpg", quality=92)
        print(f"{name:02d}.jpg f={f:.1f} yaw={angles[0]:.2f} pitch={angles[1]:.2f} roll={angles[2]:.2f}")


if __name__ == "__main__":
    main()
