import os
import tempfile
import unittest
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from docscan import __main__ as cli
from docscan import scanner, synth, threshold

PAGE_ASPECT = 850 / 1100


class ScanSyntheticPhotosTest(unittest.TestCase):
    """End to end on synthetic phone photos with known corners."""

    @classmethod
    def setUpClass(cls):
        cls.cases = []
        for seed in range(1, 13):
            photo, truth = synth.make_photo(seed=seed)
            cls.cases.append((seed, photo, truth, scanner.scan(photo)))

    def test_finds_every_page_within_two_pixels(self):
        for seed, _, truth, res in self.cases:
            self.assertTrue(res.found, f"seed {seed}")
            err = np.linalg.norm(res.corners - truth, axis=1).max()
            self.assertLess(err, 2.0, f"seed {seed}: worst corner off by {err:.2f} px")

    def test_output_has_the_pages_real_proportions(self):
        for seed, _, _, res in self.cases:
            self.assertAlmostEqual(res.aspect, PAGE_ASPECT, delta=0.02, msg=f"seed {seed}")

    def test_flattened_page_matches_the_original(self):
        seed, photo, _, _ = self.cases[0]
        res = scanner.scan(photo, crop=0)  # no crop, so it lines up with the page
        page = synth.render_page(seed=seed)
        oh, ow = res.page.shape[:2]
        ref = np.asarray(Image.fromarray(page, mode="F").resize((ow, oh), Image.Resampling.BOX))
        got = scanner.to_gray(res.page)

        def hp(a):  # high-pass: remove the lighting gradient, keep the text
            return a - threshold.box_mean(a, 15)

        g, r = hp(got), hp(ref)
        inner = (slice(5, -5), slice(5, -5))

        def corr(dy, dx):
            return np.corrcoef(g[inner].ravel(), np.roll(r, (dy, dx), (0, 1))[inner].ravel())[0, 1]

        centre = corr(0, 0)
        self.assertGreater(centre, 0.7)
        # registration: shifting the reference by one pixel any way makes it worse
        for dy, dx in [(-1, 0), (1, 0), (0, -1), (0, 1)]:
            self.assertLess(corr(dy, dx), centre)

    def test_scan_is_mostly_white_with_black_text(self):
        _, _, _, res = self.cases[2]
        self.assertEqual(res.bw.dtype, bool)
        white = res.bw.mean()
        self.assertTrue(0.85 < white < 0.99, white)

    def test_sides_rule_is_still_available(self):
        _, photo, _, res = self.cases[0]
        sides = scanner.scan(photo, aspect="sides")
        self.assertIsNone(sides.focal)
        self.assertNotAlmostEqual(sides.aspect, res.aspect, delta=0.01)
        with self.assertRaises(ValueError):
            scanner.scan(photo, aspect="square")


class ScanEdgeCasesTest(unittest.TestCase):
    def test_skewed_quads_that_no_camera_makes(self):
        for seed in (3, 27, 40):
            photo, truth = synth.make_photo(seed=seed, camera=False)
            res = scanner.scan(photo)
            self.assertTrue(res.found)
            self.assertLess(np.linalg.norm(res.corners - truth, axis=1).max(), 3.0, f"seed {seed}")

    def test_border_with_small_gaps_is_still_one_outline(self):
        # a drawn frame with a 3 px break in every side: dilating the edge map
        # by one pixel before labelling joins the pieces back into one outline
        im = Image.new("L", (500, 400), 235)
        ImageDraw.Draw(im).rectangle([80, 60, 420, 340], outline=30, width=4)
        a = np.asarray(im, dtype=np.float32).copy()
        for y0, y1, x0, x1 in [(55, 66, 200, 203), (335, 346, 300, 303), (150, 153, 75, 86), (250, 253, 415, 426)]:
            a[y0:y1, x0:x1] = 235
        det = scanner.find_document(a)
        self.assertIsNotNone(det.corners)
        np.testing.assert_allclose(det.corners, [[81.5, 61.5], [418.5, 61.5], [418.5, 338.5], [81.5, 338.5]], atol=1.0)

    def test_noisy_focal_estimate_is_not_trusted(self):
        # seed 29 is tilted about one axis only: the corners alone give f ~ 1490
        # (true 960) with a plausible-looking value, and that would make the
        # page 15% too narrow. The jitter test rejects it and uses the prior.
        photo, _ = synth.make_photo(seed=29)
        res = scanner.scan(photo)
        self.assertFalse(res.focal_estimated)
        self.assertAlmostEqual(res.aspect, PAGE_ASPECT, delta=0.01)

    def test_no_page_returns_whole_frame(self):
        rng = np.random.default_rng(0)
        noise = np.clip(100 + rng.normal(0, 3, (300, 400, 3)), 0, 255)
        res = scanner.scan(noise)
        self.assertFalse(res.found)
        np.testing.assert_array_equal(res.corners, [[0, 0], [399, 0], [399, 299], [0, 299]])
        self.assertEqual(res.page.shape[:2], (300, 400))

    def test_small_photo_is_not_upscaled_for_detection(self):
        photo, truth = synth.make_photo(seed=4, size=(360, 480))
        res = scanner.scan(photo)
        self.assertEqual(res.scale, 1.0)
        self.assertTrue(res.found)
        self.assertLess(np.linalg.norm(res.corners - truth, axis=1).max(), 2.0)

    def test_grayscale_input(self):
        photo, truth = synth.make_photo(seed=6)
        res = scanner.scan(scanner.to_gray(photo))
        self.assertTrue(res.found)
        self.assertEqual(res.page.ndim, 2)


class CliTest(unittest.TestCase):
    def test_scan_command_writes_output_and_debug_stages(self):
        photo, _ = synth.make_photo(seed=7)
        with tempfile.TemporaryDirectory() as d:
            src = os.path.join(d, "photo.jpg")
            Image.fromarray(photo.round().astype(np.uint8)).save(src, quality=92)
            code = cli.main(["scan", src, "--debug", os.path.join(d, "dbg")])
            self.assertEqual(code, 0)
            with Image.open(os.path.join(d, "photo-scan.png")) as out:
                self.assertEqual(out.mode, "L")
            stages = sorted(p.name for p in Path(d, "dbg").iterdir())
            self.assertEqual(stages, ["1-photo.jpg", "2-edges.png", "3-outline.jpg", "4-flat.jpg", "5-scan.png"])
            code = cli.main(["scan", src, "--color", "-o", os.path.join(d, "c.png")])
            self.assertEqual(code, 0)
            with Image.open(os.path.join(d, "c.png")) as out:
                self.assertEqual(out.mode, "RGB")

    def test_scan_command_aspect_flag(self):
        photo, _ = synth.make_photo(seed=19)
        with tempfile.TemporaryDirectory() as d:
            src = os.path.join(d, "p.png")
            Image.fromarray(photo.round().astype(np.uint8)).save(src)
            sizes = {}
            for mode in ("true", "sides"):
                out = os.path.join(d, f"{mode}.png")
                self.assertEqual(cli.main(["scan", src, "--aspect", mode, "-o", out]), 0)
                with Image.open(out) as im:
                    sizes[mode] = im.width / im.height
            self.assertAlmostEqual(sizes["true"], PAGE_ASPECT, delta=0.02)
            self.assertLess(sizes["sides"], 0.7)  # this pose stretches the page under the tutorial's rule

    def test_scan_command_exit_code_when_nothing_found(self):
        with tempfile.TemporaryDirectory() as d:
            src = os.path.join(d, "blank.png")
            Image.new("RGB", (200, 150), (90, 90, 90)).save(src)
            self.assertEqual(cli.main(["scan", src, "-o", os.path.join(d, "o.png")]), 2)

    def test_exif_rotation_is_applied(self):
        with tempfile.TemporaryDirectory() as d:
            src = os.path.join(d, "rot.jpg")
            im = Image.new("RGB", (40, 20), (200, 10, 10))
            exif = im.getexif()
            exif[0x0112] = 6  # "rotate 90 CW to display"
            im.save(src, exif=exif)
            self.assertEqual(cli.load(src).shape[:2], (40, 20))


if __name__ == "__main__":
    unittest.main()
