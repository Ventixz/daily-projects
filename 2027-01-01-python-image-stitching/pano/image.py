"""Small image operations. Images are float32 arrays, 0..1, rows first."""

import numpy as np
from PIL import Image


def resize(image, width, height):
    """Shrinks (or grows) an image, averaging over all pixels that are merged."""
    planes = image[..., None] if image.ndim == 2 else image
    out = [np.asarray(Image.fromarray(planes[..., c].astype(np.float32))
                      .resize((width, height), Image.Resampling.BICUBIC)) for c in range(planes.shape[2])]
    return out[0] if image.ndim == 2 else np.stack(out, axis=-1)


def blur(image, sigma):
    """Gaussian blur of a 2-D image: once along the rows, once along the columns."""
    radius = int(np.ceil(3 * sigma))
    kernel = np.exp(-0.5 * (np.arange(-radius, radius + 1) / sigma) ** 2)
    kernel = (kernel / kernel.sum()).astype(np.float32)
    for axis in (0, 1):
        pad = [(0, 0), (0, 0)]
        pad[axis] = (radius, radius)
        padded = np.pad(image, pad, mode="edge")
        size = image.shape[axis]
        image = sum(k * padded.take(range(i, i + size), axis=axis) for i, k in enumerate(kernel))
    return image


def sample(image, x, y):
    """Bilinear lookup at fractional positions. Positions outside read the nearest edge pixel."""
    height, width = image.shape[:2]
    x = np.clip(x, 0, width - 1)
    y = np.clip(y, 0, height - 1)
    x0 = np.minimum(x.astype(np.int32), max(width - 2, 0))
    y0 = np.minimum(y.astype(np.int32), max(height - 2, 0))
    x1 = np.minimum(x0 + 1, width - 1)
    y1 = np.minimum(y0 + 1, height - 1)
    fx = (x - x0).astype(np.float32)
    fy = (y - y0).astype(np.float32)
    if image.ndim == 3:
        fx, fy = fx[..., None], fy[..., None]
    top = image[y0, x0] * (1 - fx) + image[y0, x1] * fx
    bottom = image[y1, x0] * (1 - fx) + image[y1, x1] * fx
    return top * (1 - fy) + bottom * fy


def to_linear(srgb):
    """Stored pixel values -> amounts of light."""
    return np.where(srgb <= 0.04045, srgb / 12.92, ((np.maximum(srgb, 0) + 0.055) / 1.055) ** 2.4).astype(np.float32)


def to_srgb(linear):
    """Amounts of light -> stored pixel values."""
    linear = np.maximum(linear, 0)
    return np.where(linear <= 0.0031308, linear * 12.92, 1.055 * linear ** (1 / 2.4) - 0.055).astype(np.float32)
