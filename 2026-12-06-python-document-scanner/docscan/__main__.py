"""Command line: python -m docscan scan PHOTO [-o OUT] | python -m docscan demo DIR"""
from __future__ import annotations

import argparse
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

from . import scanner, synth


def load(path: str) -> np.ndarray:
    with Image.open(path) as im:
        # honour the phone's EXIF rotation, or portrait photos come in sideways
        from PIL import ImageOps

        im = ImageOps.exif_transpose(im)
        return np.asarray(im.convert("RGB"), dtype=np.float32)


def to_image(a: np.ndarray) -> Image.Image:
    if a.dtype == bool:
        return Image.fromarray((a * 255).astype(np.uint8), mode="L")
    a = np.clip(a, 0, 255).round().astype(np.uint8)
    return Image.fromarray(a, mode="RGB" if a.ndim == 3 else "L")


def outline_image(photo: np.ndarray, res: scanner.ScanResult) -> Image.Image:
    im = to_image(photo).convert("RGB")
    d = ImageDraw.Draw(im)
    pts = [tuple(p) for p in res.corners]
    lw = max(3, im.width // 200)
    d.line(pts + [pts[0]], fill=(40, 220, 60), width=lw)
    r = lw * 2
    for x, y in pts:
        d.ellipse([x - r, y - r, x + r, y + r], fill=(230, 40, 40))
    return im


def save_debug(outdir: Path, photo: np.ndarray, res: scanner.ScanResult, stem: str = "") -> None:
    outdir.mkdir(parents=True, exist_ok=True)
    p = f"{stem}-" if stem else ""
    to_image(photo).save(outdir / f"{p}1-photo.jpg", quality=88)
    to_image(res.detection.edges).save(outdir / f"{p}2-edges.png")
    outline_image(photo, res).save(outdir / f"{p}3-outline.jpg", quality=88)
    to_image(res.page).save(outdir / f"{p}4-flat.jpg", quality=90)
    to_image(res.bw).save(outdir / f"{p}5-scan.png")


def cmd_scan(args) -> int:
    photo = load(args.photo)
    res = scanner.scan(photo, block=args.block, offset=args.offset, aspect=args.aspect, focal=args.focal)
    out = Path(args.output or Path(args.photo).with_suffix("").as_posix() + "-scan.png")
    to_image(res.page if args.color else res.bw).save(out)
    if args.debug:
        save_debug(Path(args.debug), photo, res)
    corners = " ".join(f"({x:.0f},{y:.0f})" for x, y in res.corners)
    if res.found:
        how = "measured" if res.focal_estimated else "assumed"
        lens = f", focal {res.focal:.0f} px {how}" if res.focal else ""
        print(f"page found: corners {corners} -> {out} ({res.bw.shape[1]}x{res.bw.shape[0]}{lens})")
        return 0
    print(f"no four-cornered page found; used the whole frame -> {out}", file=sys.stderr)
    return 2


def cmd_demo(args) -> int:
    outdir = Path(args.dir)
    for seed in args.seeds:
        photo, truth = synth.make_photo(seed=seed)
        res = scanner.scan(photo)
        err = np.linalg.norm(res.corners - truth, axis=1).max() if res.found else float("inf")
        save_debug(outdir, photo, res, stem=f"seed{seed}")
        print(f"seed {seed}: found={res.found} worst corner error {err:.2f} px")
    return 0


def main(argv=None) -> int:
    ap = argparse.ArgumentParser(prog="docscan", description="Turn a photo of a page into a flat scan.")
    sub = ap.add_subparsers(dest="cmd", required=True)
    s = sub.add_parser("scan", help="scan a photo")
    s.add_argument("photo")
    s.add_argument("-o", "--output", help="output image (default: PHOTO-scan.png)")
    s.add_argument("--color", action="store_true", help="save the flattened colour page, not black-and-white")
    s.add_argument("--block", type=int, help="local threshold window in px (odd)")
    s.add_argument("--offset", type=float, default=10.0, help="local threshold offset (default 10)")
    s.add_argument(
        "--aspect",
        choices=["true", "sides"],
        default="true",
        help="true: recover the page's real proportions (default); sides: the tutorial's longest-side rule",
    )
    s.add_argument("--focal", type=float, help="focal length in px, used when it can't be measured from the corners")
    s.add_argument("--debug", metavar="DIR", help="also write every pipeline stage here")
    s.set_defaults(func=cmd_scan)
    d = sub.add_parser("demo", help="generate synthetic photos, scan them, write all stages")
    d.add_argument("dir")
    d.add_argument("--seeds", type=int, nargs="+", default=[1])
    d.set_defaults(func=cmd_demo)
    args = ap.parse_args(argv)
    return args.func(args)


if __name__ == "__main__":
    sys.exit(main())
