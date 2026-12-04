#!/usr/bin/env python3
"""Visual test by a person: the game and the client side by side, live, case by case.

    tools/capture/look.py [CASE ...] [--cases FILE] [--zoom Z] [capture.py's session options]

Starts the capture instance (as harness.py does, but on DP-1: Factorio with the bridge and the capture
mod), paints the case file's scenes, then for each case (all of cases.json by default):
  1. moves the player there in the game and sets the game's zoom to the case's;
  2. opens the client in a window, following the player at the same zoom, and puts the two side by
     side on --output (the game on the left half, the client on the right; needs KDE's KWin);
  3. asks you for a verdict in the terminal while you compare the two windows.
Things a still screenshot can't show are the point: motion, animation, camera smoothness, how a
feature looks when you pan and zoom. A case's `look` text in cases.json says what to look at.

At each prompt: Enter or `p` passes, `f NOTE` fails with a note, `n NOTE` passes with a note,
`r` reopens the client, `s` skips, `q` stops. The verdicts go to
~/.cache/factorio-unleashed/look/<time>/results.md (and the client's log for each case beside it).
Only one capture run at a time (they share the instance): this takes the same lock as the tester.
"""
import argparse
import fcntl
import json
import subprocess
import sys
import time
from pathlib import Path

import capture
from kwin_place import SideBySide

TOOLS = Path(__file__).resolve().parent
LOCK = capture.CACHE / "capture.lock"


def parse_args():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    capture.add_session_args(ap, client_default=capture.REPO / "client" / "target" / "release" / "unleashed")
    ap.add_argument("cases", nargs="*", metavar="CASE", help="cases to look at (default: all)")
    ap.add_argument("--cases", dest="cases_file", type=Path, default=TOOLS / "cases.json")
    ap.add_argument("--zoom", type=float, help="use this zoom for every case instead of the case's own")
    ap.set_defaults(output="DP-1")
    return ap.parse_args()


def open_client(args, zoom, log_path):
    cmd = [args.client, "--bridge", str(args.port), "--factorio", args.factorio, "--zoom", str(zoom)]
    capture.log("client: " + " ".join(map(str, cmd)))
    return subprocess.Popen(cmd, stdout=open(log_path, "w"), stderr=subprocess.STDOUT)


def close_client(proc):
    if proc and proc.poll() is None:
        proc.terminate()
        try:
            proc.wait(5)
        except subprocess.TimeoutExpired:
            proc.kill()
            proc.wait()


def ask(proc):
    """The verdict for one case: (verdict, note), or None to stop."""
    while True:
        if proc.poll() is not None:
            print(f"  (the client exited with {proc.returncode}: see its log; `r` reopens it)")
        answer = input("  [Enter/p] pass  [f NOTE] fail  [n NOTE] pass with note  [r] reopen  [s] skip  [q] quit > ")
        key, _, note = answer.strip().partition(" ")
        key = key.lower()
        if key in ("", "p", "n"):
            return "pass", note.strip()
        if key == "f":
            return "fail", note.strip() or input("  what's wrong? > ").strip()
        if key == "s":
            return "skipped", note.strip()
        if key == "q":
            return None
        if key == "r":
            return "reopen", ""
        print("  ?")


def write_results(path, results):
    lines = ["# Visual test", "", f"{time.strftime('%Y-%m-%d %H:%M')}", "",
             "| case | at | zoom | verdict | note |", "|---|---|---|---|---|"]
    for r in results:
        lines.append(f"| {r['name']} | {r['at']} | {r['zoom']} | {r['verdict']} | {r['note']} |")
    path.write_text("\n".join(lines) + "\n")


def main():
    args = parse_args()
    spec = json.loads(args.cases_file.read_text())
    cases = [c for c in spec["cases"] if not args.cases or c["name"] in args.cases]
    if args.cases and len(cases) != len(set(args.cases)):
        sys.exit(f"unknown case in {args.cases}; the cases are {[c['name'] for c in spec['cases']]}")
    run = capture.CACHE / "look" / time.strftime("%Y%m%d-%H%M%S")
    run.mkdir(parents=True, exist_ok=True)
    LOCK.parent.mkdir(parents=True, exist_ok=True)
    lock = open(LOCK, "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        sys.exit(f"another capture run holds {LOCK}; try again when it's done")

    results = []
    with capture.session(args), SideBySide(args.output, capture.log) as windows:
        for scene in spec.get("scenes", []):
            capture.paint_scene(args, scene["name"], scene["at"])
        for i, case in enumerate(cases, 1):
            zoom = args.zoom or float(case.get("zoom", 1))
            x, y = (float(v) for v in case["at"].split(","))
            capture.request(args, {"t": "goto", "x": x, "y": y, "zoom": zoom}, ("goto_done", "shot_error"))
            print(f"\n[{i}/{len(cases)}] {case['name']} at {case['at']}, zoom {zoom}")
            if case.get("look"):
                print(f"  look at: {case['look']}")
            print(f"  game left, client right on {args.output} (F follows the player, Home recentres)")
            log_path = run / f"{case['name']}-client.log"
            proc = open_client(args, zoom, log_path)
            windows.update(args.factorio_pid, proc.pid)
            try:
                while True:
                    got = ask(proc)
                    if got is None or got[0] != "reopen":
                        break
                    close_client(proc)
                    proc = open_client(args, zoom, log_path)
                    windows.update(args.factorio_pid, proc.pid)
            finally:
                close_client(proc)
            if got is None:
                break
            verdict, note = got
            results.append({"name": case["name"], "at": case["at"], "zoom": zoom, "verdict": verdict, "note": note})
            write_results(run / "results.md", results)

    if results:
        write_results(run / "results.md", results)
        print("\n" + (run / "results.md").read_text())
        print(f"saved in {run / 'results.md'}")
    failed = [r for r in results if r["verdict"] == "fail"]
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
