"""Detect and correct the skew of scanned text, without OpenCV.

Two detectors:

* :func:`skew_by_min_area_rect`: the tutorial's method. Threshold, take every
  foreground pixel, fit the minimum-area rotated rectangle around them, and read
  its angle.
* :func:`skew_by_projection_profile`: rotate the foreground pixels through
  candidate angles and keep the one whose horizontal histogram is "peakiest",
  meaning the text lines are flat.

Angles are in degrees. A positive angle means the text is rotated
counter-clockwise as you look at the image. :func:`deskew` rotates it back.
"""

from .binarize import otsu_threshold, binarize, foreground_points
from .geometry import convex_hull, min_area_rect, Rect
from .rotate import rotate
from .detect import (
    skew_by_min_area_rect,
    skew_by_projection_profile,
    detect_skew,
    deskew,
)

__all__ = [
    "otsu_threshold",
    "binarize",
    "foreground_points",
    "convex_hull",
    "min_area_rect",
    "Rect",
    "rotate",
    "skew_by_min_area_rect",
    "skew_by_projection_profile",
    "detect_skew",
    "deskew",
]
