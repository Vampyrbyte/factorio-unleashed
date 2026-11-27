#!/usr/bin/env python3
"""Compares two images of the same view: the game's screenshot and the client's rendering.

    tools/capture/diff.py GAME.png OURS.png [--out DIR]

Prints the score and writes to DIR (default: GAME's folder):
  diff.png     heatmap: each pixel's largest channel difference, x4, black = identical
  compare.png  game | ours | heatmap, side by side
Score: mean absolute error (0-255, over RGB), the share of pixels off by more than 8 and by more
than 32 (any channel), and PSNR. Alpha is ignored (both are opaque views of the world).
"""
import argparse
import sys
from pathlib import Path

import numpy as np
from PIL import Image


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("game", type=Path)
    ap.add_argument("ours", type=Path)
    ap.add_argument("--out", type=Path)
    args = ap.parse_args()
    out = args.out or args.game.parent

    game = np.asarray(Image.open(args.game).convert("RGB"), dtype=np.int16)
    ours = np.asarray(Image.open(args.ours).convert("RGB"), dtype=np.int16)
    if game.shape != ours.shape:
        sys.exit(f"sizes differ: game {game.shape[1]}x{game.shape[0]}, ours {ours.shape[1]}x{ours.shape[0]}")

    d = np.abs(game - ours)
    worst = d.max(axis=2)
    mae = d.mean()
    mse = (d.astype(np.float64) ** 2).mean()
    psnr = float("inf") if mse == 0 else 10 * np.log10(255.0 ** 2 / mse)
    over8 = (worst > 8).mean() * 100
    over32 = (worst > 32).mean() * 100

    heat = np.clip(worst * 4, 0, 255).astype(np.uint8)
    Image.fromarray(heat, "L").save(out / "diff.png")
    h, w = worst.shape
    side = Image.new("RGB", (w * 3, h))
    side.paste(Image.fromarray(game.astype(np.uint8)), (0, 0))
    side.paste(Image.fromarray(ours.astype(np.uint8)), (w, 0))
    side.paste(Image.fromarray(heat, "L").convert("RGB"), (w * 2, 0))
    side.save(out / "compare.png")

    print(f"{w}x{h}  MAE {mae:.2f}  >8: {over8:.1f}%  >32: {over32:.1f}%  PSNR {psnr:.1f} dB")
    print(f"wrote {out / 'diff.png'} and {out / 'compare.png'}")


if __name__ == "__main__":
    main()
