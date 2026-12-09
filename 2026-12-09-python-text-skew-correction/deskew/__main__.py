"""Command line: ``python -m deskew input.png [-o out.png] [--method profile|rect]``."""

from __future__ import annotations

import argparse
import sys

import numpy as np
from PIL import Image

from .detect import METHODS, deskew


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(prog="python -m deskew",
                                description="Detect and correct the skew of a scanned text image.")
    p.add_argument("input", help="image file (any format Pillow reads)")
    p.add_argument("-o", "--output", help="write the straightened image here")
    p.add_argument("--method", choices=sorted(METHODS), default="profile",
                   help="profile (default, robust) or rect (the tutorial's min-area-rect)")
    p.add_argument("--light-text", action="store_true",
                   help="text is lighter than the background")
    p.add_argument("--keep-size", action="store_true",
                   help="keep the original canvas size (corners may be clipped)")
    args = p.parse_args(argv)

    try:
        gray = np.asarray(Image.open(args.input).convert("L"))
    except (OSError, ValueError) as e:
        print(f"error: cannot read {args.input}: {e}", file=sys.stderr)
        return 1
    try:
        fixed, angle = deskew(gray, method=args.method, dark_text=not args.light_text,
                              expand=not args.keep_size)
    except ValueError as e:
        print(f"error: {e}", file=sys.stderr)
        return 1

    direction = "counter-clockwise" if angle > 0 else "clockwise" if angle < 0 else "level"
    print(f"skew: {angle:+.2f}° ({direction})")
    if args.output:
        Image.fromarray(fixed).save(args.output)
        print(f"wrote {args.output} ({fixed.shape[1]}x{fixed.shape[0]})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
