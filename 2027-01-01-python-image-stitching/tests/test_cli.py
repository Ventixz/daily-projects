import contextlib
import io
import os
import tempfile
import unittest
from pathlib import Path

import numpy as np
from PIL import Image

import world
from pano import cli


class CommandLine(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.photos, _ = world.take([(0, 0, 5), (22, 3, 0)])

    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.dir = Path(folder.name)
        for k, p in enumerate(self.photos):
            Image.fromarray(p).save(self.dir / f"p{k}.png")

    def run_cli(self, *args):
        out, err = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = cli.main([str(a) for a in args])
        return code, out.getvalue(), err.getvalue()

    def test_a_folder_twice(self):
        target = self.dir / "panorama.jpg"
        (self.dir / "notes.txt").write_text("not a photo")
        first = self.run_cli(self.dir, "-o", target)
        self.assertEqual(first[0], 0, first)
        self.assertIn("2 photos, flat", first[1])
        before = target.read_bytes()
        again = self.run_cli(self.dir, "-o", target)        # must not stitch its own result
        self.assertEqual(again[:2], first[:2])
        self.assertEqual(target.read_bytes(), before)
        self.assertEqual(len(list(self.dir.iterdir())), 4)

    def test_png_is_see_through_where_there_is_no_photo(self):
        self.assertEqual(self.run_cli(self.dir, "-o", self.dir / "out.png")[0], 0)
        with Image.open(self.dir / "out.png") as image:
            self.assertEqual(image.mode, "RGBA")
            self.assertEqual(image.getchannel("A").getextrema(), (0, 255))
        self.assertEqual(self.run_cli(self.dir / "p0.png", self.dir / "p1.png", "--crop", "-o", self.dir / "c.png")[0], 0)
        with Image.open(self.dir / "c.png") as image:
            self.assertEqual(image.mode, "RGB")

    def test_photos_lying_on_their_side(self):
        exif = Image.Exif()
        exif[0x0112] = 6                                     # "turn me a quarter clockwise"
        upright = Image.fromarray(self.photos[0])
        upright.transpose(Image.Transpose.ROTATE_90).save(self.dir / "side.jpg", exif=exif, quality=95)
        loaded = cli.load(self.dir / "side.jpg")
        self.assertEqual(loaded.shape, self.photos[0].shape)
        self.assertLess(np.abs(loaded.astype(int) - self.photos[0]).mean(), 5)

    def test_problems_are_explained(self):
        p0, p1 = self.dir / "p0.png", self.dir / "p1.png"
        broken = self.dir / "broken.jpg"
        broken.write_bytes(b"\xff\xd8\xff not really")
        stranger = self.dir / "stranger.png"
        Image.fromarray(world.take([(0,)], seed=2)[0][0]).save(stranger)
        before = p0.read_bytes()
        for args, words in [((p0,), "two photos"), ((p0, p0), "two photos"), ((p0, broken), "can't read"),
                            ((p0, self.dir / "gone.jpg"), "can't read"), ((p0, stranger), "overlap"),
                            ((p0, p1, "-o", p0), "overwritten"), ((p0, p1, "-o", self.dir / "x.gif"), "how to write"),
                            ((p0, p1, "-o", self.dir / "no" / "x.jpg"), "no folder"),
                            ((p0, p1, "--max-width", 3), "at least")]:
            if "-o" not in args:
                args += ("-o", self.dir / "out.jpg")
            code, _, err = self.run_cli(*args)
            self.assertEqual(code, 1, args)
            self.assertIn(words, err)
        self.assertEqual(p0.read_bytes(), before)
        self.assertFalse((self.dir / "out.jpg").exists())

    def test_a_failed_save_leaves_nothing_behind(self):
        target = self.dir / "out.jpg"
        target.write_bytes(b"old")
        names = sorted(os.listdir(self.dir))
        with self.assertRaises(Exception):
            cli.save(target, np.zeros((5, 5, 7)), np.ones((5, 5), bool))
        self.assertEqual(target.read_bytes(), b"old")
        self.assertEqual(sorted(os.listdir(self.dir)), names)

    def test_own_output_is_recognised(self):
        out = self.dir / "pan.jpg"
        names = {"pan.jpg": True, "pan-2.jpg": True, "pan-x.jpg": False, "pan.png": False, "IMG-2.jpg": False}
        for name, own in names.items():
            self.assertEqual(cli.is_own_output(self.dir / name, out), own, name)
        self.assertEqual(cli.numbered(out, 0).name, "pan.jpg")
        self.assertEqual(cli.numbered(out, 2).name, "pan-3.jpg")


if __name__ == "__main__":
    unittest.main()
