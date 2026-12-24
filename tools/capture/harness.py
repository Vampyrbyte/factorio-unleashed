#!/usr/bin/env python3
"""Tier-1 scene harness: every case in cases.json, in one Factorio session, scored against a baseline.

    tools/capture/harness.py [--only NAME ...] [--update-baseline] [--cases FILE] [--baseline FILE]
                             [capture.py's session options: --factorio, --client, --output, ...]

Starts the capture instance once (as capture.py does), paints the case file's scenes, and for each
case takes the client's offscreen render and the game's screenshot of the view and scores them
(diff.py). Starting Factorio is most of a single capture's time, so one session for all of them keeps
a run short.

Each score is checked against a baseline: a case regresses when a metric is worse than its
baseline by more than the tolerance (the file's default, or the case's own). Regressions and failed
cases make the exit status 1; a case clearly better than its baseline is pointed out, since the
baseline should then follow it (--update-baseline writes this run's scores for the cases run).

There are two baselines: baseline.json for a client on a GPU, and baseline-software.json for one on
software Vulkan (llvmpipe, SwiftShader), which the client's log names. The two renderers differ a
little in filtering and rounding, so scores only compare on the same kind. --baseline overrides both.

Images stay out of the repository (they're the game's pictures): each run goes to
~/.cache/factorio-unleashed/harness/<time>/, with per-case folders (game.png, ours.png, diff.png,
compare.png, crop.png), results.json and report.html with side-by-side crops; `latest` links the
newest run. Only one capture run at a time: they share the instance, its port and its display
(e.g. run it under `flock`).
"""
import argparse
import json
import math
import sys
import time
from html import escape
from pathlib import Path

import numpy as np
from PIL import Image

import capture
import diff

TOOLS = Path(__file__).resolve().parent
METRICS = [  # name, label, True if higher is better
    ("mae", "MAE", False),
    ("over8", ">8 %", False),
    ("over32", ">32 %", False),
    ("psnr", "PSNR dB", True),
]
DEFAULT_TOLERANCE = {"mae": 0.5, "over8": 1.0, "over32": 0.5, "psnr": 0.5}
CROP = 384  # the report's crop of a large view, pixels
SOFTWARE_RENDERERS = ("llvmpipe", "swiftshader")  # names of software Vulkan drivers, lower case


def parse_args():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    capture.add_session_args(ap, client_default=capture.REPO / "client" / "target" / "release" / "unleashed")
    ap.add_argument("--cases", type=Path, default=TOOLS / "cases.json")
    ap.add_argument("--baseline", type=Path, default=None,
                    help="(default: baseline.json, or baseline-software.json when the client renders in software)")
    ap.add_argument("--only", nargs="+", metavar="NAME", help="run only these cases")
    ap.add_argument("--update-baseline", action="store_true", help="write this run's scores as the baseline")
    ap.add_argument("--out", type=Path, help="run folder (default ~/.cache/factorio-unleashed/harness/<time>)")
    return ap.parse_args()


def client_renderer(log):
    """The renderer's name from the `offscreen GPU: NAME` line of a client log, or None."""
    for line in log.splitlines():
        if "offscreen GPU: " in line:
            return line.split("offscreen GPU: ", 1)[1].strip()
    return None


def is_software(renderer):
    """Whether a renderer name is a software Vulkan driver (None: unknown, so not)."""
    return renderer is not None and any(s in renderer.lower() for s in SOFTWARE_RENDERERS)


def session_renderer(run, cases):
    """The first renderer named in the client logs of the cases that ran, in case order; None if there is none."""
    for case in cases:
        path = run / case["name"] / "client.log"
        if path.exists():
            renderer = client_renderer(path.read_text())
            if renderer is not None:
                return renderer
    return None


def run_case(args, case, out):
    """Captures and scores one case; returns its scores (or {"error": ...})."""
    out.mkdir(parents=True, exist_ok=True)
    at, zoom, size = case["at"], float(case.get("zoom", 1)), case.get("size", "1024x1024")
    try:
        tick = capture.capture_pair(args, out, case["name"], at, zoom, size, int(case.get("water_tick", 0)),
                                    hand=case.get("hand"), cursor=case.get("cursor"))
        scores = diff.score(out / "game.png", out / "ours.png", out)
    except (SystemExit, ValueError, OSError) as e:  # capture.py's failures exit; carry on with the rest
        return {"error": str(e)[-2000:]}
    scores["game_tick"] = tick
    write_crop(out, case.get("crop"))
    return scores


def write_crop(out, crop):
    """crop.png: game | ours | heatmap of `crop` (x, y, w, h), or of the worst CROP-sized window."""
    game, ours, heat = (Image.open(out / f) for f in ("game.png", "ours.png", "diff.png"))
    w, h = game.size
    if crop is None:
        cw, ch = min(CROP, w), min(CROP, h)
        # The window with the most error, on a coarse grid (a summed-area table makes it cheap).
        sat = np.asarray(heat, dtype=np.float64).cumsum(0).cumsum(1)
        sat = np.pad(sat, ((1, 0), (1, 0)))
        best, crop = -1, (0, 0, cw, ch)
        for y in range(0, h - ch + 1, 32):
            for x in range(0, w - cw + 1, 32):
                s = sat[y + ch, x + cw] - sat[y, x + cw] - sat[y + ch, x] + sat[y, x]
                if s > best:
                    best, crop = s, (x, y, cw, ch)
    x, y, cw, ch = crop
    box = (x, y, x + cw, y + ch)
    side = Image.new("RGB", (cw * 3 + 8, ch), "white")
    for i, im in enumerate((game, ours, heat)):
        side.paste(im.convert("RGB").crop(box), (i * (cw + 4), 0))
    side.save(out / "crop.png")
    (out / "crop.json").write_text(json.dumps(list(crop)))


def judge(scores, base, default_tol):
    """'fail', 'regressed', 'better', 'ok' or 'new', and the metrics that made it so."""
    if "error" in scores:
        return "fail", []
    if base is None:
        return "new", []
    tol = dict(default_tol, **base.get("tolerance", {}))
    worse, better = [], []
    for m, _, higher in METRICS:
        if m not in base:
            continue
        delta = (scores[m] - base[m]) if higher else (base[m] - scores[m])  # > 0: better
        if not math.isfinite(delta):
            continue
        if delta < -tol[m]:
            worse.append(m)
        elif delta > tol[m]:
            better.append(m)
    if worse:
        return "regressed", worse
    return ("better", better) if better else ("ok", [])


def fmt(v):
    return "-" if v is None else ("inf" if v == float("inf") else f"{v:.2f}")


def summary(cases, results, baseline):
    lines = [f"{'case':<14}{'status':<11}" + "".join(f"{label:>17}" for _, label, _ in METRICS)]
    for case in cases:
        r = results[case["name"]]
        base = baseline["cases"].get(case["name"])
        cells = ""
        for m, _, _ in METRICS:
            now = r["scores"].get(m)
            was = base.get(m) if base else None
            cells += f"{fmt(now) + (' (' + fmt(was) + ')' if was is not None else ''):>17}"
        lines.append(f"{case['name']:<14}{r['status']:<11}{cells}")
        if r["status"] == "fail":
            lines.append("    " + r["scores"]["error"].strip().splitlines()[-1])
    return "\n".join(lines)


def write_report(run, cases, results, baseline, took, renderer, baseline_name):
    rows, sections = [], []
    for case in cases:
        name = case["name"]
        r, base = results[name], baseline["cases"].get(name) or {}
        cells = "".join(
            f"<td>{fmt(r['scores'].get(m))}<br><small>{fmt(base.get(m))}</small></td>" for m, _, _ in METRICS
        )
        rows.append(f"<tr class='{r['status']}'><td><a href='#{escape(name)}'>{escape(name)}</a></td>"
                    f"<td>{r['status']} {escape(' '.join(r['why']))}</td>{cells}</tr>")
        view = f"at {case['at']}, zoom {case.get('zoom', 1)}, {case.get('size', '1024x1024')}"
        if "error" in r["scores"]:
            body = f"<pre>{escape(r['scores']['error'])}</pre>"
        else:
            crop = json.loads((run / name / "crop.json").read_text())
            body = (f"<p>game | ours | heatmap (x4), crop {crop} - full view: "
                    f"<a href='{name}/compare.png'>compare.png</a></p>"
                    f"<img src='{name}/crop.png' alt='{escape(name)} crop'>")
        sections.append(f"<section id='{escape(name)}'><h2>{escape(name)} <small>{r['status']} - "
                        f"{escape(view)}</small></h2>{body}</section>")
    head = "".join(f"<th>{escape(label)}</th>" for _, label, _ in METRICS)
    (run / "report.html").write_text(f"""<!doctype html>
<html lang="en"><head><meta charset="utf-8"><title>Scene harness</title>
<style>
body {{ font: 14px system-ui, sans-serif; margin: 16px; background: #fff; color: #111; }}
table {{ border-collapse: collapse; }} td, th {{ border: 1px solid #ccc; padding: 4px 8px; text-align: right; }}
td:first-child, td:nth-child(2) {{ text-align: left; }} small {{ color: #666; }}
tr.regressed td, tr.fail td {{ background: #fdd; }} tr.better td {{ background: #dfd; }}
img {{ max-width: 100%; image-rendering: pixelated; }}
</style></head><body>
<h1>Scene harness</h1>
<p>{time.strftime('%Y-%m-%d %H:%M')}, {took:.0f} s. renderer: {escape(renderer)}; baseline: {escape(baseline_name)}.
Scores with the baseline beneath.</p>
<table><tr><th>case</th><th>status</th>{head}</tr>{''.join(rows)}</table>
{''.join(sections)}
</body></html>
""")


def update_baseline(path, baseline, results):
    for name, r in results.items():
        if "error" in r["scores"]:
            continue
        entry = baseline["cases"].setdefault(name, {})
        entry.update({m: round(r["scores"][m], 2) for m, _, _ in METRICS if math.isfinite(r["scores"][m])})
    baseline["cases"] = dict(sorted(baseline["cases"].items()))
    path.write_text(json.dumps(baseline, indent=1) + "\n")


def main():
    args = parse_args()
    spec = json.loads(args.cases.read_text())
    # Play cases are played by a person in look.py, not captured.
    cases = [c for c in spec["cases"] if "play" not in c and (not args.only or c["name"] in args.only)]
    if args.only and len(cases) != len(set(args.only)):
        sys.exit(f"unknown case in {args.only}; the cases are {[c['name'] for c in spec['cases']]}")
    root = capture.CACHE / "harness"
    run = args.out or root / time.strftime("%Y%m%d-%H%M%S")
    run.mkdir(parents=True, exist_ok=True)
    started = time.time()
    results = {}
    with capture.session(args):
        # All the scenes, whichever cases run, so the world is the same for a case either way.
        for scene in spec.get("scenes", []):
            capture.paint_scene(args, scene["name"], scene["at"])
        # The client draws the surface's time of day, and the screenshots are taken at noon: a long session would
        # run into dusk, so the surface is frozen at noon for all of them.
        capture.set_daytime(args, 0)
        for case in cases:
            capture.log(f"case {case['name']}")
            results[case["name"]] = {"scores": run_case(args, case, run / case["name"])}
    took = time.time() - started

    renderer = session_renderer(run, cases)
    if args.baseline is not None:
        baseline_path = args.baseline
    elif is_software(renderer):
        baseline_path = TOOLS / "baseline-software.json"
    else:
        baseline_path = TOOLS / "baseline.json"
    if renderer is None:
        renderer = "unknown"
    baseline = json.loads(baseline_path.read_text()) if baseline_path.exists() else {}
    baseline.setdefault("_doc", "Expected scores per case in cases.json "
                                "(harness.py; --update-baseline rewrites the scores).")
    baseline.setdefault("tolerance", DEFAULT_TOLERANCE)
    baseline.setdefault("cases", {})

    for case in cases:
        r = results[case["name"]]
        r["status"], r["why"] = judge(r["scores"], baseline["cases"].get(case["name"]), baseline["tolerance"])
    (run / "results.json").write_text(json.dumps({"cases": cases, "results": results, "seconds": took,
                                                  "renderer": renderer}, indent=1))
    write_report(run, cases, results, baseline, took, renderer, baseline_path.name)
    if not args.out:
        latest = root / "latest"
        if latest.is_symlink() or latest.exists():
            latest.unlink()
        latest.symlink_to(run.name)

    print("\n" + summary(cases, results, baseline) + "\n")
    print(f"renderer: {renderer}; baseline: {baseline_path.name}")
    print(f"{len(cases)} cases in {took:.0f} s; report: {run / 'report.html'}")
    statuses = [r["status"] for r in results.values()]
    if args.update_baseline:
        update_baseline(baseline_path, baseline, results)
        print(f"baseline updated: {baseline_path}")
    elif "better" in statuses:
        print("some cases beat their baseline: --update-baseline to keep them there")
    sys.exit(1 if ("fail" in statuses or ("regressed" in statuses and not args.update_baseline)) else 0)


if __name__ == "__main__":
    main()
