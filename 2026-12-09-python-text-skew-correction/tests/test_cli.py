import contextlib
import io
import os
import tempfile
import unittest

import numpy as np
from PIL import Image

from deskew.__main__ import main
from deskew.synth import skewed, text_page


class CliTest(unittest.TestCase):
    def run_cli(self, *argv):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = main(list(argv))
        return code, out.getvalue(), err.getvalue()

    def test_detects_and_writes(self):
        with tempfile.TemporaryDirectory() as d:
            src, dst = os.path.join(d, "in.png"), os.path.join(d, "out.png")
            Image.fromarray(skewed(text_page(), -4.0)).save(src)
            code, out, _ = self.run_cli(src, "-o", dst)
            self.assertEqual(code, 0)
            self.assertIn("skew: -4.00° (clockwise)", out)
            self.assertTrue(os.path.exists(dst))
            code, out, _ = self.run_cli(dst, "--method", "rect")
            angle = float(out.split()[1].rstrip("°"))
            self.assertAlmostEqual(angle, 0.0, delta=0.35)

    def test_colour_input_is_converted(self):
        with tempfile.TemporaryDirectory() as d:
            src = os.path.join(d, "in.jpg")
            gray = skewed(text_page(), 6.0)
            Image.fromarray(np.dstack([gray] * 3)).save(src, quality=90)
            code, out, _ = self.run_cli(src)
            self.assertEqual(code, 0)
            self.assertIn("counter-clockwise", out)

    def test_errors_are_reported_not_raised(self):
        with tempfile.TemporaryDirectory() as d:
            blank = os.path.join(d, "blank.png")
            Image.new("L", (40, 40), 255).save(blank)
            code, _, err = self.run_cli(blank, "--method", "rect")
            self.assertEqual(code, 1)
            self.assertIn("no foreground pixels", err)
            code, _, err = self.run_cli(os.path.join(d, "missing.png"))
            self.assertEqual(code, 1)
            self.assertIn("cannot read", err)


if __name__ == "__main__":
    unittest.main()
