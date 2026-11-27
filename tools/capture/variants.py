#!/usr/bin/env python3
"""Recovers which tile picture the game drew at each tile of a zoom-2 screenshot.

    tools/capture/variants.py GAME.png --at X,Y [--dump DUMP.json] [--out FILE.json]

The screenshot must be at zoom 2 (64 pixels per tile: the high-resolution tile sheets' own scale), so
each candidate is compared texel for texel. Every tile is matched against every one-tile cell of every
main picture (size 1 pictures, and each cell of the 2x2, 4x4 and 8x8 ones), by mean absolute error:
kept if under MAX_MAE and clearly ahead of the runner-up (MARGIN). The game's textures are compressed
in video memory (DXT), so even the right cell is off by a few levels (about 3 on average, against
about 14 for wrong ones); decoratives drawn over a tile raise its error.

Tiles that are cells of the same picture with the same north-west corner are one placement. Big
pictures are *not* placed on blocks aligned to their size (found this way), so nothing is assumed
about where they go.

Output (JSON): {"tiles": [{"x","y","tile","size","variant","cx","cy","mae"} or {"x","y","tile":null}],
"pictures": [{"x","y" (north-west corner), "tile","size","variant","seen" (cells matched)}]}.
"""
import argparse
import glob
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

MAX_MAE = 7.0
MARGIN = 1.6
COARSE = 8      # the first pass compares images reduced this many times
SHORTLIST = 12  # candidates kept from the first pass
PX = 64  # pixels per tile at zoom 2


def load_dump(path):
    if path:
        return json.load(open(path))
    found = sorted(glob.glob(str(Path.home() / ".cache/factorio-unleashed/dumps/*/data-raw-dump.json")))
    if not found:
        sys.exit("no data dump found (pass --dump)")
    return json.load(open(found[0]))


def resolve(file, factorio):
    mod, rest = file[2:].split("__/", 1)
    return factorio / "data" / mod / rest


class Candidates:
    """Every one-tile cell of every main picture: an array (n, 64, 64, 3) and its labels
    (tile, size, variant, cx, cy)."""

    def __init__(self, dump, factorio):
        cells, labels = [], []
        images = {}
        for name, proto in dump["tile"].items():
            for m in proto.get("variants", {}).get("main", []) or []:
                size = int(m.get("size", 1))
                count = int(m.get("count", 1))
                if abs(float(m.get("scale", 1)) - 0.5) > 1e-6:
                    continue  # only the 64 px/tile sheets compare texel for texel at zoom 2
                cell = size * PX
                ll = int(m.get("line_length", count)) or count
                y0 = int(m.get("y", 0))
                f = m["picture"]
                if f not in images:
                    images[f] = np.asarray(Image.open(resolve(f, factorio)).convert("RGB"), dtype=np.float32)
                img = images[f]
                for i in range(count):
                    x, y = (i % ll) * cell, y0 + (i // ll) * cell
                    if y + cell > img.shape[0] or x + cell > img.shape[1]:
                        continue
                    for cy in range(size):
                        for cx in range(size):
                            cells.append(img[y + cy * PX:y + (cy + 1) * PX, x + cx * PX:x + (cx + 1) * PX])
                            labels.append((name, size, i, cx, cy))
        self.cells = np.stack(cells)
        self.labels = labels
        self.coarse = reduce(self.cells)

    def best(self, block):
        """The best cell for a 64x64 block: (label, mae, runner-up mae)."""
        coarse = np.abs(self.coarse - reduce(block[None])).mean(axis=(1, 2, 3))
        short = np.argsort(coarse)[:SHORTLIST]
        mae = np.abs(self.cells[short] - block[None]).mean(axis=(1, 2, 3))
        order = np.argsort(mae)
        return self.labels[short[order[0]]], float(mae[order[0]]), float(mae[order[1]])


def reduce(a):
    """(n, h, w, 3) images averaged over COARSE x COARSE blocks."""
    n, h, w, c = a.shape
    return a.reshape(n, h // COARSE, COARSE, w // COARSE, COARSE, c).mean(axis=(2, 4), dtype=np.float32)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("game", type=Path)
    ap.add_argument("--at", required=True, help="the screenshot's centre, X,Y in tiles")
    ap.add_argument("--dump", type=Path)
    ap.add_argument("--factorio", type=Path, default=Path.home() / "factorio")
    ap.add_argument("--out", type=Path)
    args = ap.parse_args()

    img = np.asarray(Image.open(args.game).convert("RGB"), dtype=np.int16)
    h, w = img.shape[:2]
    cx, cy = (float(v) for v in args.at.split(","))
    x0, y0 = cx - w / PX / 2, cy - h / PX / 2
    if x0 != int(x0) or y0 != int(y0):
        sys.exit("the screenshot's corner must be on a tile corner")
    x0, y0 = int(x0), int(y0)
    tw, th = w // PX, h // PX
    cands = Candidates(load_dump(args.dump), args.factorio)
    print(f"candidate cells: {len(cands.labels)}")
    img = img.astype(np.float32)
    tiles, pictures = [], {}
    for ty in range(th):
        for tx in range(tw):
            wx, wy = x0 + tx, y0 + ty
            label, mae, second = cands.best(img[ty * PX:(ty + 1) * PX, tx * PX:(tx + 1) * PX])
            if mae > MAX_MAE or second < mae * MARGIN:
                tiles.append({"x": wx, "y": wy, "tile": None})
                continue
            name, size, variant, cx, cy = label
            tiles.append({"x": wx, "y": wy, "tile": name, "size": size, "variant": variant, "cx": cx, "cy": cy,
                          "mae": round(mae, 2)})
            key = (wx - cx, wy - cy, name, size, variant)
            pictures[key] = pictures.get(key, 0) + 1
    pics = [{"x": k[0], "y": k[1], "tile": k[2], "size": k[3], "variant": k[4], "seen": n} for k, n in pictures.items()]
    matched = sum(1 for t in tiles if t["tile"])
    by_size = {}
    for p in pics:
        by_size[p["size"]] = by_size.get(p["size"], 0) + 1
    print(f"{tw}x{th} tiles, {matched} matched ({matched / len(tiles):.0%}); pictures by size: "
          + ", ".join(f"{s}: {n}" for s, n in sorted(by_size.items())))
    out = args.out or args.game.with_name("variants.json")
    out.write_text(json.dumps({"tiles": tiles, "pictures": pics}))
    print(f"wrote {out}")


if __name__ == "__main__":
    main()
