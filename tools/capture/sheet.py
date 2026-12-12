#!/usr/bin/env python3
"""Review sheet for the static play cases: the game and the client side by side, for a person to confirm.

    tools/capture/sheet.py [CASE ...] [--client CLIENT] [--out DIR] [--size WxH]

Every case in cases.json with a `still` (or the ones named) is captured once per still: capture.py takes the
game's own window (--nested --window-grab, with the case's setup and the still's hand, cursor and scene) and
the client's view of the same spot. Each pair becomes one image, the game on the left and the client on the
right, with the case's title and steps under them. index.html lists the images, and says which captures failed.

A capture starts Factorio, so a sheet takes about a minute per still. Hold the capture lock while it runs:
    flock ~/.cache/factorio-unleashed/capture.lock tools/capture/sheet.py
"""
import argparse
import html
import json
import math
import subprocess
import sys
import time
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

import capture

TOOLS = Path(__file__).resolve().parent
GAP = 8  # pixels between the two views
LABEL_H = 36  # the strip above the views, with "game" and "client" in it
MARGIN = 12  # pixels round the text under the views
TAIL_LINES = 12  # lines of capture.py's output shown for a failed capture
FONTS = {  # bold?: font files to try, in order; Pillow's built-in font is the fallback
    True: ["/usr/share/fonts/TTF/DejaVuSans-Bold.ttf", "/usr/share/fonts/liberation/LiberationSans-Bold.ttf"],
    False: ["/usr/share/fonts/TTF/DejaVuSans.ttf", "/usr/share/fonts/liberation/LiberationSans-Regular.ttf"],
}


def parse_args():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("names", nargs="*", metavar="CASE", help="cases to capture (default: every case with `still`)")
    ap.add_argument("--client", type=Path, default=capture.REPO / "client" / "target" / "release" / "unleashed",
                    help="the client to capture (default client/target/release/unleashed)")
    ap.add_argument("--out", type=Path,
                    help="output folder (default ~/.cache/factorio-unleashed/sheet/<time>)")
    ap.add_argument("--size", default="768x512", help="each view's size WxH (default 768x512)")
    args = ap.parse_args()
    try:
        w, h = (int(v) for v in args.size.lower().split("x"))
    except ValueError:
        ap.error(f"--size must be WxH, not {args.size!r}")
    if not (1 <= w <= capture.NESTED_SIZE[0] and 1 <= h <= capture.NESTED_SIZE[1]):
        ap.error(f"--size must be positive and at most the game window, {capture.NESTED_SIZE[0]}x{capture.NESTED_SIZE[1]}")
    args.view = (w, h)
    return args


def stills_of(case):
    """The case's `still` as a list: it may be one spec or a list of them."""
    still = case.get("still") or []
    return still if isinstance(still, list) else [still]


def font(size, bold):
    """A TrueType font of the given size from FONTS, or Pillow's default one if none is installed."""
    for path in FONTS[bold]:
        if Path(path).exists():
            return ImageFont.truetype(path, size)
    return ImageFont.load_default(size=size)


def wrap(text, face, width):
    """The lines of text that fit in width pixels, broken at spaces."""
    lines, line = [], ""
    for word in text.split():
        trial = f"{line} {word}".strip()
        if line and face.getlength(trial) > width:
            lines.append(line)
            line = word
        else:
            line = trial
    if line:
        lines.append(line)
    return lines


def compose(window_png, ours_png, view, case, target):
    """Writes the game's view (cropped from its window, centred), the client's view and the text into target."""
    w, h = view
    with Image.open(window_png) as win:
        win = win.convert("RGB")
        left_x, top_y = (win.width - w) // 2, (win.height - h) // 2
        game = win.crop((left_x, top_y, left_x + w, top_y + h))
    with Image.open(ours_png) as ours:
        client = ours.convert("RGB")

    width = 2 * w + GAP
    name_face, title_face, step_face, label_face = font(16, False), font(22, True), font(18, False), font(20, True)
    text_width = width - 2 * MARGIN
    text = [(name_face, case["name"], (110, 110, 110))]
    text += [(title_face, line, (0, 0, 0)) for line in wrap(case.get("title", case["name"]), title_face, text_width)]
    for step in case.get("play") or []:
        text += [(step_face, line, (0, 0, 0)) for line in wrap(step, step_face, text_width)]
    line_gap = 6
    text_h = sum(face.getmetrics()[0] + face.getmetrics()[1] + line_gap for face, _, _ in text)

    canvas = Image.new("RGB", (width, LABEL_H + h + MARGIN + text_h + MARGIN), (255, 255, 255))
    draw = ImageDraw.Draw(canvas)
    for x, label in ((0, "game"), (w + GAP, "client")):
        draw.text((x + 6, LABEL_H // 2), label, font=label_face, fill=(0, 0, 0), anchor="lm")
    canvas.paste(game, (0, LABEL_H))
    canvas.paste(client, (w + GAP, LABEL_H))
    y = LABEL_H + h + MARGIN
    for face, line, colour in text:
        draw.text((MARGIN, y), line, font=face, fill=colour)
        y += face.getmetrics()[0] + face.getmetrics()[1] + line_gap
    canvas.save(target)


def capture_still(args, name, case, index, still, scenes, shot):
    """Runs capture.py for one still into the folder shot. Returns None on success, else why it failed."""
    cx, cy = (math.floor(float(v)) for v in case["at"].split(","))
    cmd = [sys.executable, str(TOOLS / "capture.py"), "--client", str(args.client), "--nested", "--window-grab",
           "--setup-case", name, "--size", f"{args.view[0]}x{args.view[1]}", "--name", f"{name}-{index}",
           "--out", str(shot)]
    if still.get("hand"):
        cmd += ["--hand", still["hand"]]
    if still.get("cursor"):
        dx, dy = still["cursor"]
        cmd += ["--cursor", f"{cx + dx + 0.5},{cy + dy + 0.5}"]  # the tile's centre
    if still.get("scene"):
        scene = scenes.get(still["scene"])
        if scene is None:
            return f"no scene named {still['scene']!r}"
        cmd += ["--scene", scene["name"], "--scene-at", scene["at"]]
    shot.mkdir(parents=True, exist_ok=True)
    r = subprocess.run(cmd, capture_output=True, text=True)
    output = r.stdout + r.stderr
    (shot / "capture.log").write_text(output)
    if r.returncode != 0:
        tail = "\n".join(output.strip().splitlines()[-TAIL_LINES:])
        return f"capture.py exited {r.returncode}:\n{tail}"
    for needed in ("window.png", "ours.png"):
        if not (shot / needed).exists():
            return f"capture.py made no {needed}"
    return None


def write_index(out, rows, failed):
    """index.html in out: a summary line, then each image with its case name. Failures are listed with their output."""
    total = len(rows) + len(failed)
    if failed:
        summary = f"{len(failed)} of {total} captures failed."
    else:
        summary = f"All {total} captures made."
    parts = [
        "<!DOCTYPE html>", "<html><head><meta charset=\"utf-8\"><title>Review sheet</title>",
        "<style>body{font-family:sans-serif;max-width:1600px;margin:1em auto;}"
        "img{width:100%;border:1px solid #ccc;}h2{margin:1.2em 0 0.3em;font-size:1.1em;}"
        "pre{background:#f4f4f4;padding:0.5em;}</style></head><body>",
        f"<p><b>{html.escape(summary)}</b></p>",
    ]
    for label, reason in failed:
        parts.append(f"<h2>{html.escape(label)}: failed</h2><pre>{html.escape(reason)}</pre>")
    for label, png in rows:
        parts.append(f"<h2>{html.escape(label)}</h2><img src=\"{html.escape(png)}\" alt=\"{html.escape(label)}\">")
    parts.append("</body></html>")
    target = out / "index.html"
    target.write_text("\n".join(parts) + "\n")
    return target


def main():
    args = parse_args()
    # capture.py --setup-case reads this same file.
    spec = json.loads((TOOLS / "cases.json").read_text())
    cases = {c["name"]: c for c in spec["cases"]}
    scenes = {s["name"]: s for s in spec.get("scenes", [])}
    have = [name for name, c in cases.items() if stills_of(c)]
    unknown = [name for name in args.names if name not in have]
    if unknown:
        sys.exit(f"no case with `still` named {', '.join(unknown)}; the cases with `still` are: "
                 f"{', '.join(have) or 'none yet'}")
    names = args.names or have
    jobs = [(name, i, still) for name in names for i, still in enumerate(stills_of(cases[name]))]
    if not jobs:
        print("no case has `still` yet: nothing to capture")
        return
    if not args.client.exists():
        sys.exit(f"no client at {args.client}; build it first (cargo build --release)")
    out = args.out or capture.CACHE / "sheet" / time.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)

    rows, failed = [], []  # rows: (label, image file name); failed: (label, why)
    for k, (name, index, still) in enumerate(jobs, 1):
        label = f"{name}-{index}"
        print(f"[{k}/{len(jobs)}] {label}", flush=True)
        shot = out / label
        why = capture_still(args, name, cases[name], index, still, scenes, shot)
        if why is None:
            try:
                compose(shot / "window.png", shot / "ours.png", args.view, cases[name], out / f"{label}.png")
            except OSError as e:
                why = f"could not compose the image: {e}"
        if why is None:
            rows.append((label, f"{label}.png"))
            print(f"  {out / label}.png", flush=True)
        else:
            failed.append((label, why))
            print(f"  FAILED: {why.splitlines()[0]} (output in {shot / 'capture.log'})", flush=True)

    index = write_index(out, rows, failed)
    print(f"{len(rows)} made, {len(failed)} failed")
    print(f"index: {index}")
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
