#!/usr/bin/env python3
"""Visual test by a person: the game and the client side by side, live, case by case.

    tools/capture/look.py [CASE ...] [--cases FILE] [--zoom Z] [capture.py's session options]

Starts the capture instance (as harness.py does, but on DP-1: Factorio with the bridge and the capture
mod), paints the case file's scenes, then for each case (by default all of cases.json but the play cases):
  1. moves the player there in the game and sets the game's zoom to the case's;
  2. opens the client in a window, following the player at the same zoom, and puts the two side by
     side on --output (the game on the left half, the client on the right; needs KDE's KWin);
  3. asks you for a verdict in the terminal while you compare the two windows.
Things a still screenshot can't show are the point: motion, animation, camera smoothness, how a
feature looks when you pan and zoom. A case's `look` text in cases.json says what to look at.
A `play` case is played: you control the character from the client window with your Factorio keys
(the client reads them from the config the running game loaded; look.py prints them), following
the numbered steps it prints; in a fail note, say which step (`f 3 stops short of the chest`).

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
    ap.add_argument("cases", nargs="*", metavar="CASE",
                    help="cases to look at (default: all but the play cases, which are only run when named)")
    ap.add_argument("--cases", dest="cases_file", type=Path, default=TOOLS / "cases.json")
    ap.add_argument("--zoom", type=float, help="use this zoom for every case instead of the case's own")
    ap.set_defaults(output="DP-1")
    args = ap.parse_args()
    if args.nested:
        ap.error("look.py shows the game on screen; --nested doesn't apply")
    return args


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


# The controls a play case's steps use, in the order they are shown, unless the case lists its own
# (`controls`).
PLAY_CONTROLS = ["move-up", "move-down", "move-left", "move-right", "mine", "pick-items", "rotate",
                 "reverse-rotate", "toggle-map", "zoom-in", "zoom-out"]


def client_keys(log_path, timeout=10.0):
    """The client's `keys:` log line as {control: keys}, waiting for it up to `timeout` s; {} if none."""
    end = time.time() + timeout
    while time.time() < end:
        try:
            for line in log_path.read_text(errors="replace").splitlines():
                if " keys: " in line:
                    pairs = line.split(" keys: ", 1)[1].split(", ")
                    return dict(p.split("=", 1) for p in pairs if "=" in p)
        except FileNotFoundError:
            pass
        time.sleep(0.25)
    return {}


def show_play(case, log_path):
    """Prints a play case's keys and numbered steps."""
    keys = client_keys(log_path)
    print("  PLAY: click the client window (right) so it gets the keyboard, then use your Factorio keys.")
    if keys:
        print("  Your keys (from the config the game loaded):")
        for name in case.get("controls", PLAY_CONTROLS):
            if name in keys:
                print(f"    {name:15} {keys[name]}")
    else:
        print("  (the client hasn't said which keys it read yet: see its log)")
    print("  Try each step; a fail note names the step:")
    for n, step in enumerate(case["play"], 1):
        print(f"   {n}. {step}")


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
             "| case | title | at | zoom | verdict | note |", "|---|---|---|---|---|---|"]
    for r in results:
        lines.append(f"| {r['name']} | {r['title']} | {r['at']} | {r['zoom']} | {r['verdict']} | {r['note']} |")
    path.write_text("\n".join(lines) + "\n")


def main():
    args = parse_args()
    spec = json.loads(args.cases_file.read_text())
    # By default every look case; play cases only when named.
    cases = [c for c in spec["cases"] if (c["name"] in args.cases if args.cases else "play" not in c)]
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
            if case.get("setup"):
                # The case's spot goes with the setup, so it can clear and build round it.
                reply = capture.request(args, dict(case["setup"], t="setup", x=x, y=y),
                                        ("setup_done", "shot_error"))
                if reply["t"] != "setup_done":
                    sys.exit(f"the case's setup failed: {reply.get('error')}")
                missing = reply.get("missing") or []
                capture.log("set up the player" + (f" (not given: {', '.join(missing)})" if missing else ""))
            print(f"\n[{i}/{len(cases)}] {case['name']} at {case['at']}, zoom {zoom}")
            if case.get("title"):
                print(f"  TEST: {case['title']}")
            if case.get("look"):
                print(f"  look at: {case['look']}")
            print(f"  game left, client right on {args.output}; the client follows the player (your map key"
                  " gives a free camera)")
            log_path = run / f"{case['name']}-client.log"
            proc = open_client(args, zoom, log_path)
            windows.update(args.factorio_pid, proc.pid)
            if case.get("play"):
                show_play(case, log_path)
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
            results.append({"name": case["name"], "title": case.get("title", ""), "at": case["at"], "zoom": zoom,
                            "verdict": verdict, "note": note})
            write_results(run / "results.md", results)

    if results:
        write_results(run / "results.md", results)
        print("\n" + (run / "results.md").read_text())
        print(f"saved in {run / 'results.md'}")
    failed = [r for r in results if r["verdict"] == "fail"]
    sys.exit(1 if failed else 0)


if __name__ == "__main__":
    main()
