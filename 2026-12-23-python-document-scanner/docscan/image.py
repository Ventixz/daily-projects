"""Image-processing building blocks. Images are float32 arrays, 0..255, indexed [y, x]."""

import numpy as np


def to_gray(rgb):
    """Rec. 601 luma, the weights cv2.cvtColor uses."""
    if rgb.ndim == 2:
        return rgb.astype(np.float32)
    return rgb[..., :3].astype(np.float32) @ np.array([0.299, 0.587, 0.114], np.float32)


def convolve1d(img, kernel, axis):
    """Correlate with an odd-length kernel along one axis, reflecting at the border."""
    r = len(kernel) // 2
    pad = [(0, 0), (0, 0)]
    pad[axis] = (r, r)
    padded = np.pad(img, pad, mode="reflect")
    n = img.shape[axis]
    out = np.zeros(img.shape, np.float32)
    for i, k in enumerate(kernel):
        out += np.float32(k) * (padded[i:i + n] if axis == 0 else padded[:, i:i + n])
    return out


def gaussian_blur(img, sigma):
    r = max(1, int(np.ceil(3 * sigma)))
    x = np.arange(-r, r + 1)
    k = np.exp(-x * x / (2 * sigma * sigma))
    k /= k.sum()
    # A 2-D Gaussian is the product of two 1-D ones: O(r) per pixel, not O(r^2).
    return convolve1d(convolve1d(img, k, 0), k, 1)


def sobel(img):
    smooth, diff = (1, 2, 1), (-1, 0, 1)
    gx = convolve1d(convolve1d(img, smooth, 0), diff, 1)
    gy = convolve1d(convolve1d(img, smooth, 1), diff, 0)
    return gx, gy


def non_max_suppression(gx, gy):
    """Gradient magnitude, kept only where it peaks across the edge."""
    mag = np.hypot(gx, gy)
    p = np.pad(mag, 1)
    h, w = mag.shape

    def shifted(dy, dx):
        return p[1 + dy:1 + dy + h, 1 + dx:1 + dx + w]

    # The gradient direction, folded to 0..180 degrees and rounded to one of 4 axes.
    sector = np.round(np.degrees(np.arctan2(gy, gx)) / 45).astype(int) % 4
    keep = np.zeros(mag.shape, bool)
    for s, (dy, dx) in enumerate([(0, 1), (1, 1), (1, 0), (1, -1)]):
        # > on one side and >= on the other keeps exactly one pixel of a tie.
        peak = (mag > shifted(-dy, -dx)) & (mag >= shifted(dy, dx))
        keep |= (sector == s) & peak
    return np.where(keep, mag, 0)


def label_components(mask):
    """8-connected components: (labels, count), 0 = background.

    Works on horizontal runs, not pixels, so the Python loop stays short.
    """
    parent = []

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    padded = np.pad(mask.astype(np.int8), ((0, 0), (1, 1)))
    d = np.diff(padded, axis=1)
    ys, starts = np.nonzero(d == 1)
    ends = np.nonzero(d == -1)[1]  # exclusive
    ys, starts, ends = ys.tolist(), starts.tolist(), ends.tolist()

    prev, cur, cur_y = [], [], -2
    j = 0
    for i, (y, s, e) in enumerate(zip(ys, starts, ends)):
        parent.append(i)
        if y != cur_y:
            prev = cur if y == cur_y + 1 else []
            cur, cur_y, j = [], y, 0
        # Runs touch when they overlap or meet diagonally.
        while j < len(prev) and ends[prev[j]] < s:
            j += 1
        k = j
        while k < len(prev) and starts[prev[k]] <= e:
            a, b = find(prev[k]), find(i)
            if a != b:
                parent[max(a, b)] = min(a, b)
            k += 1
        cur.append(i)

    labels = np.zeros(mask.shape, np.int32)
    ids = {}
    for i, (y, s, e) in enumerate(zip(ys, starts, ends)):
        labels[y, s:e] = ids.setdefault(find(i), len(ids) + 1)
    return labels, len(ids)


def hysteresis(thin, low, high):
    """Keep weak edges only when they connect to a strong one."""
    labels, n = label_components(thin >= low)
    strong = np.zeros(n + 1, bool)
    strong[labels[thin >= high]] = True
    strong[0] = False
    return strong[labels]


def canny(img, low, high):
    return hysteresis(non_max_suppression(*sobel(img)), low, high)


def dilate(mask, r=1):
    """Grow by r pixels in all 8 directions."""
    h, w = mask.shape
    p = np.pad(mask, r)
    rows = np.zeros((h + 2 * r, w), bool)
    for d in range(2 * r + 1):
        rows |= p[:, d:d + w]
    out = np.zeros((h, w), bool)
    for d in range(2 * r + 1):
        out |= rows[d:d + h]
    return out


def bilinear(img, x, y):
    """Sample at float positions; positions outside use the nearest border pixel."""
    h, w = img.shape[:2]
    x = np.clip(x, 0, w - 1)
    y = np.clip(y, 0, h - 1)
    x0 = np.minimum(x.astype(np.intp), max(w - 2, 0))
    y0 = np.minimum(y.astype(np.intp), max(h - 2, 0))
    x1, y1 = np.minimum(x0 + 1, w - 1), np.minimum(y0 + 1, h - 1)
    fx, fy = (x - x0).astype(np.float32), (y - y0).astype(np.float32)
    if img.ndim == 3:
        fx, fy = fx[..., None], fy[..., None]
    top = img[y0, x0] * (1 - fx) + img[y0, x1] * fx
    bottom = img[y1, x0] * (1 - fx) + img[y1, x1] * fx
    return top * (1 - fy) + bottom * fy


def box_mean(img, r):
    """Mean over a (2r+1)^2 window, cropped at the border, at a cost independent of r."""
    h, w = img.shape
    # float64: a float32 running sum loses whole gray levels within a few megapixels.
    integral = np.zeros((h + 1, w + 1), np.float64)
    integral[1:, 1:] = img.astype(np.float64).cumsum(0).cumsum(1)
    y0, y1 = np.maximum(np.arange(h) - r, 0), np.minimum(np.arange(h) + r + 1, h)
    x0, x1 = np.maximum(np.arange(w) - r, 0), np.minimum(np.arange(w) + r + 1, w)
    total = (integral[y1][:, x1] - integral[y0][:, x1]
             - integral[y1][:, x0] + integral[y0][:, x0])
    return total / np.outer(y1 - y0, x1 - x0)


def adaptive_threshold(gray, radius, ink):
    """Black where a pixel is darker than its neighbourhood by more than the fraction `ink`.

    A fraction, not a fixed offset: shadow multiplies paper and ink alike.
    """
    return np.where(gray > box_mean(gray, radius) * (1 - ink), 255, 0).astype(np.uint8)
