#!/usr/bin/env python3
"""Measures inserter hands: the game's per-tick hand positions against the client's drawn hands.

    tools/capture/hand_trace.py [--case NAME] [--seconds S] [--radius R] [--cases-file FILE] [capture.py's session options]
    tools/capture/hand_trace.py --self-test

Runs one look case's scene in the capture instance, as look.py does, with the game and the client both
running. The game's capture mod logs every inserter's held-stack position per tick (`hands`), and the
client logs every hand it draws (`--hand-trace`). The run writes both logs and a report to
~/.cache/factorio-unleashed/hand-trace/<time>/, then prints the per-inserter numbers:
  - err: how far the client's hand is from the game's, in tiles (mean, p95, max);
  - rest_jumps: steps of the client's hand while the game's hand is at rest (H1: the hand creeps
    along the belt while it fills, and the client steps at each event);
  - swing_jumps: steps while the game's hand is swinging;
  - lags: for each game swing start, the time the client's swing starts after it, in ticks (H2).
The numbers are measurements; they don't change the client.
"""
import argparse
import fcntl
import json
import math
import shutil
import statistics
import subprocess
import sys
import time
from pathlib import Path

import capture
import look
from kwin_place import SideBySide

TOOLS = Path(__file__).resolve().parent
SWING = 0.02  # tiles per tick: a hand moving at least this fast is swinging, below it is at rest
JUMP = 0.05  # tiles: a client step larger than the game's own move over the frame by this much
REST_TICKS = 5  # ticks at rest before a swing start counts
MATCH_BEFORE = 5  # a client start may come this many ticks before the game's start ...
MATCH_AFTER = 15  # ... or this many after it


def load_game(path):
    """The game's hand positions: {unit: {tick: (hx, hy)}}, from the capture mod's rows (no header)."""
    units = {}
    for line in Path(path).read_text().splitlines():
        parts = line.split(",")
        if len(parts) < 9:
            continue
        units.setdefault(int(parts[1]), {})[int(parts[0])] = (float(parts[6]), float(parts[7]))
    return units


def load_names(path):
    """The prototype name of each unit in the game's log: {unit: name}."""
    names = {}
    for line in Path(path).read_text().splitlines():
        parts = line.split(",")
        if len(parts) >= 9:
            names[int(parts[1])] = parts[2]
    return names


def load_client(path):
    """The client's drawn hands: {unit: [(t, x, y)]} from the `f` rows, in file order."""
    units = {}
    for line in Path(path).read_text().splitlines():
        parts = line.split(",")
        if len(parts) < 8 or parts[0] != "f":
            continue
        units.setdefault(int(parts[4]), []).append((float(parts[2]), float(parts[5]), float(parts[6])))
    return units


def truth(game_unit, t):
    """The game's hand at time t (ticks), interpolated between the ticks around it; None if one is missing."""
    t0 = math.floor(t)
    a = game_unit.get(t0)
    b = game_unit.get(t0 + 1)
    if a is None or b is None:
        return None
    f = t - t0
    return (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f)


def tick_speed(game_unit, k):
    """How far the game's hand moved from tick k to k+1 (tiles), or None if a tick is missing."""
    a = game_unit.get(k)
    b = game_unit.get(k + 1)
    if a is None or b is None:
        return None
    return math.hypot(b[0] - a[0], b[1] - a[1])


def game_starts(game_unit):
    """The ticks at which the game's hand starts a swing: it moves fast after REST_TICKS ticks at rest."""
    starts = []
    for T in sorted(game_unit):
        speed = tick_speed(game_unit, T)
        if speed is None or speed < SWING:
            continue
        before = [tick_speed(game_unit, k) for k in range(T - REST_TICKS, T)]
        if all(s is not None and s < SWING for s in before):
            starts.append(T)
    return starts


def _used(game_unit, frames):
    """The client frames the game can be compared with, as (t, x, y, truth)."""
    used = []
    for t, x, y in frames:
        g = truth(game_unit, t)
        if g is not None:
            used.append((t, x, y, g))
    return used


def client_starts(used):
    """The times at which the client's hand starts a swing, after REST_TICKS of client time at rest."""
    starts = []
    rest_from = None  # the time the current run of resting frames began
    for (t0, x0, y0, _), (t1, x1, y1, _) in zip(used, used[1:]):
        dt = t1 - t0
        if dt <= 0:
            continue
        if math.hypot(x1 - x0, y1 - y0) / dt >= SWING:
            if rest_from is not None and t0 - rest_from >= REST_TICKS:
                starts.append(t1)
            rest_from = None
        elif rest_from is None:
            rest_from = t0
    return starts


def match_starts(game, client):
    """The lag (client start minus game start, ticks) of each game start, matched to the first free client start."""
    lags = []
    taken = set()
    for T in game:
        for i, tc in enumerate(client):
            if i not in taken and T - MATCH_BEFORE <= tc <= T + MATCH_AFTER:
                taken.add(i)
                lags.append(tc - T)
                break
    return lags


def analyse(game_unit, frames):
    """Compares one inserter's drawn hand (frames: [(t, x, y)]) with the game's: err, jumps and swing lags."""
    used = _used(game_unit, frames)
    errs = sorted(math.hypot(x - g[0], y - g[1]) for _, x, y, g in used)
    n = len(errs)
    rest_jumps = swing_jumps = 0
    for (t0, x0, y0, g0), (t1, x1, y1, g1) in zip(used, used[1:]):
        if t1 - t0 <= 0:
            continue
        moved = math.hypot(x1 - x0, y1 - y0)
        game_moved = math.hypot(g1[0] - g0[0], g1[1] - g0[1])
        if moved <= game_moved + JUMP:
            continue
        before = truth(game_unit, t1 - 1)
        if before is None:
            continue
        if math.hypot(g1[0] - before[0], g1[1] - before[1]) < SWING:
            rest_jumps += 1
        else:
            swing_jumps += 1
    return {
        "frames": n,
        "err_mean": sum(errs) / n if n else float("nan"),
        "err_p95": errs[int(0.95 * (n - 1))] if n else float("nan"),
        "err_max": errs[-1] if n else float("nan"),
        "rest_jumps": rest_jumps,
        "swing_jumps": swing_jumps,
        "lags": match_starts(game_starts(game_unit), client_starts(used)),
    }


def self_test():
    """Checks the analysis on synthetic hands: no jumps when the client follows the game, and jump and lag cases."""

    def game_hand():
        # At rest until tick 20, swinging at 0.1 tiles per tick until 30, then at rest again.
        return {T: (0.0 if T <= 20 else 0.1 * (T - 20) if T <= 30 else 1.0, 0.0) for T in range(0, 41)}

    def on_truth(g, end, extra=lambda t: (0.0, 0.0)):
        frames = []
        for k in range(int(end * 4) + 1):
            t = k * 0.25
            p = truth(g, t)
            frames.append((t, p[0] + extra(t)[0], p[1] + extra(t)[1]))
        return frames

    g = game_hand()
    assert game_starts(g) == [20], f"game starts {game_starts(g)}"

    # (i) The client follows the game exactly: no jumps, one lag of 0.25 ticks.
    r = analyse(g, on_truth(g, 35))
    assert r["rest_jumps"] == 0, f"(i) rest jumps {r}"
    assert r["swing_jumps"] == 0, f"(i) swing jumps {r}"
    assert r["err_max"] < 1e-9, f"(i) err_max {r['err_max']}"
    assert len(r["lags"]) == 1 and 0.0 <= r["lags"][0] <= 0.25, f"(i) lags {r['lags']}"

    # (ii) The client rests at the start until t = 23, then jumps to the game's hand and follows it.
    frames = [(t, 0.0, 0.0) if t < 23 else (t, truth(g, t)[0], truth(g, t)[1]) for t, _, _ in on_truth(g, 35)]
    r = analyse(g, frames)
    assert r["swing_jumps"] >= 1, f"(ii) swing jumps {r}"
    assert len(r["lags"]) == 1 and 2.75 <= r["lags"][0] <= 3.25, f"(ii) lags {r['lags']}"

    # (iii) The client is 0.1 tiles off on t in [10, 12): a step out at 10 and back at 12, both at rest.
    r = analyse(g, on_truth(g, 35, extra=lambda t: (0.1, 0.0) if 10 <= t < 12 else (0.0, 0.0)))
    assert r["rest_jumps"] == 2, f"(iii) rest jumps {r}"
    print("self-test ok")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    capture.add_session_args(ap, client_default=capture.REPO / "client" / "target" / "release" / "unleashed")
    ap.add_argument("--case", default="play-bulk-inserter-2", help="the case whose scene to measure")
    ap.add_argument("--seconds", type=int, default=20, help="how long to log the hands for (default 20)")
    ap.add_argument("--radius", type=float, default=4, help="log the inserters within this many tiles (default 4)")
    ap.add_argument("--cases-file", type=Path, default=TOOLS / "cases.json")
    ap.add_argument("--self-test", action="store_true", help="check the analysis on synthetic data and exit")
    ap.set_defaults(output="DP-1")
    args = ap.parse_args()
    if args.self_test:
        self_test()
        return

    spec = json.loads(args.cases_file.read_text())
    case = next((c for c in spec["cases"] if c["name"] == args.case), None)
    if case is None:
        sys.exit(f"no case named {args.case} in {args.cases_file}")
    x, y = (float(v) for v in case["at"].split(","))

    out = capture.CACHE / "hand-trace" / time.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    look.LOCK.parent.mkdir(parents=True, exist_ok=True)
    lock = open(look.LOCK, "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(f"another capture run holds {look.LOCK}; try again when it's done")

    game_csv = capture.instance_dir(args) / "write" / "script-output" / "capture" / "hands.csv"
    with capture.session(args), SideBySide(args.output, capture.log) as windows:
        for scene in spec.get("scenes", []):
            capture.paint_scene(args, scene["name"], scene["at"])
        capture.request(args, {"t": "goto", "x": x, "y": y, "zoom": 1}, ("goto_done", "shot_error"))
        if case.get("setup"):
            reply = capture.request(args, dict(case["setup"], t="setup", x=x, y=y), ("setup_done", "shot_error"))
            if reply["t"] != "setup_done":
                sys.exit(f"the case's setup failed: {reply.get('error')}")

        proc = subprocess.Popen(
            [args.client, "--bridge", str(args.port), "--factorio", args.factorio, "--zoom", "2",
             "--hand-trace", str(out / "client.csv")],
            stdout=open(out / "client.log", "w"), stderr=subprocess.STDOUT)
        try:
            time.sleep(2)
            windows.update(args.factorio_pid, proc.pid)
            time.sleep(3)  # connect and warm up

            game_csv.unlink(missing_ok=True)
            reply = capture.request(args, {"t": "hands", "x": x, "y": y, "r": args.radius,
                                           "ticks": args.seconds * 60, "path": "capture/hands.csv"},
                                    ("hands_started", "hands_busy"))
            if reply["t"] == "hands_busy":
                sys.exit("the capture mod is already logging hands; try again when it's done")

            # The log is written once, after its last tick: wait until it exists and stops growing.
            deadline = time.time() + args.seconds + 15
            last = None
            while time.time() < deadline:
                size = game_csv.stat().st_size if game_csv.exists() else 0
                if size and size == last:
                    break
                last = size
                time.sleep(1)
            else:
                sys.exit(f"the game didn't finish its hands log in time (no file at {game_csv})")
            shutil.copy(game_csv, out / "game.csv")
        finally:
            look.close_client(proc)

    game = load_game(out / "game.csv")
    names = load_names(out / "game.csv")
    client = load_client(out / "client.csv") if (out / "client.csv").exists() else {}
    if not client:
        print("warning: the client's hand log is empty (its window may have been occluded)")
    report = []
    for unit in sorted(set(game) & set(client)):
        r = analyse(game[unit], client[unit])
        lags = r["lags"]
        median = f"{statistics.median(lags):.3f}" if lags else "n/a"
        report.append(
            f"{unit} {names.get(unit, '?')} {r['frames']} {r['err_mean']:.3f} {r['err_p95']:.3f} {r['err_max']:.3f} "
            f"{r['rest_jumps']} {r['swing_jumps']} lags=[{', '.join(f'{v:.3f}' for v in lags)}] median_lag={median}")
    (out / "report.txt").write_text("\n".join(report) + "\n")
    for line in report:
        print(line)
    print(f"saved in {out}")


if __name__ == "__main__":
    main()
