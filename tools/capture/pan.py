#!/usr/bin/env python3
"""Pan smoothness check: the client pans at a constant speed and its frame log is judged.

    tools/capture/pan.py [--speed PX_PER_SEC] [--seconds S] [--warmup S] [--offline]
                         [--present-mode MODE] [--out DIR]
    tools/capture/pan.py --self-test

Builds the release client, runs it with --auto-pan, --stats-csv and --exit-after, and reads the
per-frame CSV it writes (rows after the warmup). It reports, in DIR/report.md and on stdout:
  - the frame interval: median (the refresh interval), p99 and max, and the hitches (frames whose
    interval is over 1.5 x the median);
  - the camera step: the expected step is speed x median interval; a step error is a frame whose
    snapped step is more than 1 px away from it. Also the mean and standard deviation of the step.
The verdict passes when hitches are at most 0.5% and step errors at most 1% of the frames.
Exit status 0 on pass, 1 on fail. Needs a display, like the client itself.
"""
import argparse
import csv
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path

TOOLS = Path(__file__).resolve().parent
CLIENT = TOOLS.parents[1] / "client"
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "factorio-unleashed"

HITCH_FACTOR = 1.5
HITCH_LIMIT = 0.005
STEP_TOLERANCE_PX = 1.0
STEP_ERROR_LIMIT = 0.01


def parse_args():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--speed", type=float, default=960, help="pan speed in physical px per second (default 960)")
    ap.add_argument("--seconds", type=float, default=20, help="how long to pan (default 20)")
    ap.add_argument("--warmup", type=float, default=3, help="seconds at the start left out of the report (default 3)")
    ap.add_argument("--offline", action="store_true", help="don't connect to the bridge (test grid only)")
    ap.add_argument("--present-mode", help="pass through to the client (fifo, mailbox, immediate, fifo-relaxed)")
    ap.add_argument("--out", type=Path, help="folder for the CSV and report (default: under the cache, by time)")
    ap.add_argument("--self-test", action="store_true", help="check the report maths on synthetic rows and exit")
    return ap.parse_args()


def percentile(sorted_values, p):
    """The value at fraction p, nearest rank, as the client's own frame stats take it."""
    return sorted_values[round((len(sorted_values) - 1) * p)]


def analyse(rows, speed, warmup_ms):
    """The pan report for `rows`: dicts with t_ms, interval_ms, snapped_step_px (floats), from
    `speed` px per second, leaving out the rows before `warmup_ms`.

    The first frame has no interval and no step, so it's left out too. Raises ValueError when
    no frames are left.
    """
    frames = [r for r in rows if r["t_ms"] >= warmup_ms and r["interval_ms"] > 0]
    if not frames:
        raise ValueError("no frames after the warmup")
    intervals = sorted(r["interval_ms"] for r in frames)
    median = statistics.median(intervals)
    hitches = sum(1 for r in frames if r["interval_ms"] > HITCH_FACTOR * median)
    expected = speed * median / 1000.0
    # Frames with no step measured (the zoom changed) write 0 for both: left out of the step maths.
    snapped = [r["snapped_step_px"] for r in frames if r["raw_step_px"] or r["snapped_step_px"]] or [0.0]
    errors = sum(1 for s in snapped if abs(s - expected) > STEP_TOLERANCE_PX)
    n = len(frames)
    hitch_share = hitches / n
    error_share = errors / n
    failed = []
    if hitch_share > HITCH_LIMIT:
        failed.append("hitches")
    if error_share > STEP_ERROR_LIMIT:
        failed.append("step errors")
    return {
        "frames": n,
        "interval_median_ms": median,
        "interval_p99_ms": percentile(intervals, 0.99),
        "interval_max_ms": intervals[-1],
        "hitches": hitches,
        "hitch_share": hitch_share,
        "expected_step_px": expected,
        "step_errors": errors,
        "step_error_share": error_share,
        "snapped_mean_px": statistics.fmean(snapped),
        "snapped_sd_px": statistics.pstdev(snapped),
        "verdict": "fail" if failed else "pass",
        "failed": failed,
    }


def report_text(result, speed, warmup_s, csv_path):
    r = result
    lines = [
        "# Pan smoothness",
        "",
        f"Speed {speed:g} px/s, {r['frames']} frames after {warmup_s:g} s of warmup (from {csv_path.name}).",
        "",
        "| measure | value |",
        "|---|---|",
        f"| frame interval median (refresh) | {r['interval_median_ms']:.2f} ms |",
        f"| frame interval p99 | {r['interval_p99_ms']:.2f} ms |",
        f"| frame interval max | {r['interval_max_ms']:.2f} ms |",
        f"| hitches (over 1.5 x median) | {r['hitches']} ({100 * r['hitch_share']:.2f}%) |",
        f"| expected step | {r['expected_step_px']:.2f} px |",
        f"| step errors (over 1 px off) | {r['step_errors']} ({100 * r['step_error_share']:.2f}%) |",
        f"| snapped step mean | {r['snapped_mean_px']:.2f} px |",
        f"| snapped step sd | {r['snapped_sd_px']:.3f} px |",
        "",
        f"Verdict: **{r['verdict']}**" + (f" ({', '.join(r['failed'])} over the limit)" if r["failed"] else ""),
        "",
    ]
    return "\n".join(lines)


def read_rows(path):
    with open(path, newline="") as f:
        return [
            {
                "t_ms": float(row["t_ms"]),
                "interval_ms": float(row["interval_ms"]),
                "raw_step_px": float(row["raw_step_px"]),
                "snapped_step_px": float(row["snapped_step_px"]),
                "skipped": int(row["skipped"]),
            }
            for row in csv.DictReader(f)
        ]


def build_client():
    target = Path(os.environ.get("CARGO_TARGET_DIR") or CLIENT / "target")
    if not target.is_absolute():
        target = CLIENT / target
    subprocess.run(["cargo", "build", "--release", "-p", "unleashed"], cwd=CLIENT, check=True)
    return target / "release" / "unleashed"


def self_test():
    # 60 frames at the refresh interval, one 40 ms hitch; each step is the 16 px that 960 px/s
    # takes in 16.67 ms.
    rows = [{"t_ms": 16.67 * i, "interval_ms": 16.67, "raw_step_px": 16.0, "snapped_step_px": 16.0}
            for i in range(1, 61)]
    rows.append({"t_ms": rows[-1]["t_ms"] + 40.0, "interval_ms": 40.0, "raw_step_px": 16.0,
                 "snapped_step_px": 16.0})
    r = analyse(rows, 960, 0)
    assert r["hitches"] == 1, r
    assert r["step_errors"] == 0, r
    assert r["frames"] == 61, r
    # One hitch in 61 frames is 1.6%, over the 0.5% limit: the verdict is a fail, on hitches.
    assert r["verdict"] == "fail" and r["failed"] == ["hitches"], r
    assert abs(r["expected_step_px"] - 16.0) < 0.05, r
    # Steps off by more than 1 px in one frame in ten are a fail.
    bad = [dict(row, snapped_step_px=row["snapped_step_px"] + 2.0) if i % 10 == 0 else row
           for i, row in enumerate(rows)]
    r = analyse(bad, 960, 0)
    assert r["step_errors"] == 7 and r["verdict"] == "fail" and r["failed"] == ["hitches", "step errors"], r
    # Frames before the warmup are left out.
    r = analyse(rows, 960, 500)
    assert r["frames"] == sum(1 for row in rows if row["t_ms"] >= 500), r
    print("ok")


def main():
    args = parse_args()
    if args.self_test:
        self_test()
        return 0
    client = build_client()
    out = args.out or CACHE / "pan" / time.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    csv_path = out / "frames.csv"
    cmd = [str(client), "--auto-pan", f"{args.speed:g}", "--stats-csv", str(csv_path),
           "--exit-after", f"{args.seconds:g}"]
    if args.offline:
        cmd.append("--offline")
    if args.present_mode:
        cmd += ["--present-mode", args.present_mode]
    print(f"[pan] client: {' '.join(cmd)}", flush=True)
    with open(out / "client.log", "w") as log:
        try:
            proc = subprocess.run(cmd, stdout=log, stderr=subprocess.STDOUT, timeout=args.seconds + 60)
        except subprocess.TimeoutExpired:
            sys.exit(f"the client didn't exit after {args.seconds:g} s; see {out / 'client.log'}")
    if proc.returncode != 0:
        sys.exit(f"the client exited with {proc.returncode}; see {out / 'client.log'}")
    rows = read_rows(csv_path)
    try:
        result = analyse(rows, args.speed, args.warmup * 1000)
    except ValueError as e:
        sys.exit(f"{e}; see {csv_path}")
    text = report_text(result, args.speed, args.warmup, csv_path)
    (out / "report.md").write_text(text)
    print(text)
    print(f"saved in {out}")
    return 0 if result["verdict"] == "pass" else 1


if __name__ == "__main__":
    sys.exit(main())
