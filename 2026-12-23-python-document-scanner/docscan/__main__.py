import argparse
import os
import sys

import numpy as np
from PIL import Image, ImageDraw, ImageOps

from .scan import ASPECTS, ScanError, scan


def parse_corners(text):
    try:
        pts = [tuple(float(v) for v in p.split(",")) for p in text.split()]
    except ValueError:
        pts = []
    if len(pts) != 4 or any(len(p) != 2 for p in pts):
        raise argparse.ArgumentTypeError('expected "x,y x,y x,y x,y"')
    return pts


def load(path):
    with Image.open(path) as img:
        img = ImageOps.exif_transpose(img)  # phones store "rotate me" as metadata
        if "A" in img.getbands() or "transparency" in img.info:
            img = img.convert("RGBA")
            img = Image.alpha_composite(Image.new("RGBA", img.size, "white"), img)
        return np.asarray(img.convert("RGB"))


def main(argv=None):
    ap = argparse.ArgumentParser(prog="docscan", description=__import__("docscan").__doc__)
    ap.add_argument("photo")
    ap.add_argument("-o", "--output", required=True, help=".png, .jpg, .pdf, ...")
    ap.add_argument("--mode", choices=["bw", "gray", "color"], default="bw")
    ap.add_argument("--aspect", choices=["auto", *ASPECTS], default="auto")
    ap.add_argument("--corners", type=parse_corners, metavar='"x,y x,y x,y x,y"',
                    help="skip detection and use these, in any order")
    ap.add_argument("--rotate", type=int, choices=[0, 90, 180, 270], default=0,
                    help="turn the result clockwise")
    ap.add_argument("--debug", metavar="FILE", help="also save the photo with the outline drawn")
    a = ap.parse_args(argv)
    try:
        for out in filter(None, (a.output, a.debug)):
            if os.path.exists(out) and os.path.samefile(out, a.photo):
                raise ScanError("refusing to overwrite the photo")
        rgb = load(a.photo)
        page, quad = scan(rgb, a.mode, a.corners, a.aspect)
        page = np.ascontiguousarray(np.rot90(page, -a.rotate // 90))
        Image.fromarray(page).save(a.output)
        if a.debug:
            shown = Image.fromarray(rgb)
            line = [tuple(p) for p in quad] + [tuple(quad[0])]
            ImageDraw.Draw(shown).line(line, fill=(255, 0, 80), width=max(2, max(shown.size) // 250))
            shown.save(a.debug)
    except (ScanError, OSError, ValueError, Image.DecompressionBombError) as e:
        print(f"docscan: {e}", file=sys.stderr)
        return 1
    print("corners: " + " ".join(f"{x:.1f},{y:.1f}" for x, y in quad))
    print(f"wrote {a.output} ({page.shape[1]}x{page.shape[0]}, {a.mode})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
