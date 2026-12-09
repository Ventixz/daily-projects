"""Compare the from-scratch pieces with OpenCV, the library the tutorial uses.

Skipped when opencv-python is not installed: it is a dev-only dependency.
"""

import unittest

import numpy as np

from deskew import min_area_rect, otsu_threshold, rotate
from deskew.synth import skewed, text_page

from tests.test_binarize import between_variance

try:
    import cv2
except ImportError:  # pragma: no cover
    cv2 = None


@unittest.skipIf(cv2 is None, "opencv-python not installed")
class OpenCVCrossCheck(unittest.TestCase):
    def test_otsu_matches_cv2(self):
        rng = np.random.default_rng(4)
        for _ in range(20):
            dark = rng.normal(rng.uniform(20, 90), 15, 2000)
            light = rng.normal(rng.uniform(150, 230), 15, 6000)
            gray = np.clip(np.concatenate([dark, light]), 0, 255).astype(np.uint8).reshape(80, 100)
            t_cv, _ = cv2.threshold(gray, 0, 255, cv2.THRESH_BINARY | cv2.THRESH_OTSU)
            # Both maximise the same score, but near-ties can pick different t
            # (OpenCV keeps the first maximum, we take the middle of a tied run).
            # So compare the scores: ours must be at least as good.
            ours, theirs = between_variance(gray, otsu_threshold(gray)), between_variance(gray, int(t_cv))
            self.assertGreaterEqual(ours, theirs * (1 - 1e-9))
            # When the two t differ they sit in a run of empty bins, so the
            # pixels they separate are identical.
            np.testing.assert_array_equal(gray <= otsu_threshold(gray), gray <= int(t_cv))

    def test_min_area_rect_area_matches_cv2(self):
        rng = np.random.default_rng(9)
        for _ in range(20):
            pts = (rng.normal(size=(60, 2)) * rng.uniform(5, 40, size=2)).astype(np.float32)
            (_, _), (w, h), _ = cv2.minAreaRect(pts)
            self.assertAlmostEqual(min_area_rect(pts.astype(np.float64)).area, w * h,
                                   delta=w * h * 1e-4)

    def test_tutorial_pipeline_agrees_on_angle(self):
        """The tutorial's exact steps, run with cv2, against ours.

        cv2.minAreaRect's angle convention changed in OpenCV 4.5.1, which is
        why the tutorial's ``if angle < -45`` fix-up gives wrong answers on new
        versions. Its rectangle doesn't care about the convention, so take the
        box points and measure the side nearest horizontal ourselves.
        """
        page = text_page()
        for angle in [-20.0, -3.0, 5.0, 33.0]:
            img = skewed(page, angle)
            thresh = cv2.threshold(cv2.bitwise_not(img), 0, 255,
                                   cv2.THRESH_BINARY | cv2.THRESH_OTSU)[1]
            coords = np.column_stack(np.where(thresh > 0))[:, ::-1].astype(np.float32)
            box = cv2.boxPoints(cv2.minAreaRect(coords))
            sides = [box[(i + 1) % 4] - box[i] for i in range(4)]
            angles = [np.degrees(np.arctan2(-d[1], d[0])) for d in sides]
            folded = [((a + 45) % 90) - 45 for a in angles]
            cv_angle = min(folded, key=abs) if abs(abs(folded[0]) - 45) > 1e-3 else folded[0]
            ours = min_area_rect(np.column_stack(np.nonzero(img <= otsu_threshold(img)))[:, ::-1]
                                 .astype(np.float64)).angle
            self.assertAlmostEqual(cv_angle, ours, delta=0.1, msg=f"at {angle}°")

    def test_rotate_close_to_warp_affine(self):
        img = text_page()
        h, w = img.shape
        for angle in [7.0, -23.0]:
            M = cv2.getRotationMatrix2D(((w - 1) / 2, (h - 1) / 2), angle, 1.0)
            ref = cv2.warpAffine(img, M, (w, h), flags=cv2.INTER_LINEAR,
                                 borderMode=cv2.BORDER_CONSTANT, borderValue=255)
            ours = rotate(img, angle, expand=False)
            diff = np.abs(ref.astype(int) - ours.astype(int))
            # OpenCV uses fixed-point weights, so allow small rounding gaps.
            self.assertLess(diff.mean(), 1.0)
            self.assertLess(np.percentile(diff, 99.5), 8)


if __name__ == "__main__":
    unittest.main()
