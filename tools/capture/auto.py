#!/usr/bin/env python3
"""Plays each case's `auto` script in the client and checks what the game's player built.

    tools/capture/auto.py [CASE ...] [--cases FILE] [--out DIR] [--client-timeout SECONDS]
                          [capture.py's session options: --factorio, --client, --port, ...]

Starts the capture instance hidden in gamescope (as capture.py --nested does), with the bridge and the
unleashed-capture mod, and paints the case file's scenes. Then, for each case (every case with `auto`, or
the ones named):
  1. the game's player goes to the case's `at`, and its `setup` is built there, if the case has one;
  2. the mod's `state` request reads what the player's and the enemy's forces have within `r` tiles of `at`, and
     the player's inventory, cursor and selected gun (before);
  3. the client runs hidden, playing the case's `auto` script (`--input-script`), with the mouse
     positions in tiles from `at`;
  4. the state is read again (after), and the case is judged against its `expect`.
A case with `"window": "1280x720"` is played in a window of that size, at most 1280x720 (without it the client's is
800x600, which is too narrow for the shortcut bar).
A case with `"needs": "quality"` is skipped (SKIP, status "skipped") when the quality mod isn't active in the instance.

Each case goes to OUT/<case>/ (script.json, client.log, state.json); the verdicts go to OUT/results.json.
The default OUT is ~/.cache/factorio-unleashed/auto/<time>. The client's window is never on the desktop.
Only one run at a time: they share the instance and its port (e.g. run it under `flock`).
"""
import argparse
import json
import math
import os
import signal
import subprocess
import sys
import time
from pathlib import Path

import capture

TOOLS = Path(__file__).resolve().parent
DEFAULT_RADIUS = 10  # tiles either side of `at` that a case looks at, unless its expect or setup says
POSITION_TOLERANCE = 0.01  # tiles
HEALTH_TOLERANCE = 0.02  # a fraction of full health, unless the expected entry says `health_within`
CLIENT_WINDOW = ["--backend", "headless", "--expose-wayland", "-W", "1280", "-H", "720", "-w", "1280", "-h", "720"]
START = "script: start"  # the client's first log line for a script


def parse_args():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    capture.add_session_args(ap, client_default=capture.REPO / "client" / "target" / "release" / "unleashed")
    ap.add_argument("cases", nargs="*", metavar="CASE",
                    help="cases to run (default: every case with `auto`)")
    ap.add_argument("--cases", dest="cases_file", type=Path, default=TOOLS / "cases.json")
    ap.add_argument("--out", type=Path, help="output folder (default ~/.cache/factorio-unleashed/auto/<time>)")
    ap.add_argument("--client-timeout", type=float, default=120,
                    help="seconds the client may play one case before it is killed (default 120)")
    args = ap.parse_args()
    args.nested = True  # the game always runs hidden
    return args


def select_cases(spec, names):
    """The cases to run: those named (each must have `auto`), else every case with `auto`."""
    auto = [c for c in spec["cases"] if "auto" in c]
    if not names:
        return auto
    known = {c["name"]: c for c in auto}
    unknown = [n for n in names if n not in known]
    if unknown:
        sys.exit(f"no case with `auto` named {', '.join(unknown)}; the cases with auto are {[c['name'] for c in auto]}")
    return [known[n] for n in names]


def in_tiles(step, cx, cy):
    """A script step for the client: a `mouse` in tiles from (cx, cy) becomes the world tile's centre."""
    if "mouse" not in step:
        return step
    dx, dy = step["mouse"]
    return dict(step, mouse=[cx + dx + 0.5, cy + dy + 0.5])


def radius(case):
    """How far from `at` the case looks: its expect's r, else its setup's clear, else DEFAULT_RADIUS."""
    setup = case.get("setup") or {}
    return int(case.get("expect", {}).get("r", setup.get("clear", DEFAULT_RADIUS)))


def vehicle_slot(slot):
    """A vehicle's request slot as [SLOT, ITEM, MIN, MAX or None]: the state's object (max left out when none) or a list."""
    if isinstance(slot, dict):
        return [slot.get("slot"), slot.get("item"), slot.get("min"), slot.get("max")]
    return list(slot)


def state_request(case, x, y, r):
    """The `state` request for a case: its position and radius, and the floor spots its expect names (`floors`,
    the [dx, dy] of each, left out when there are none)."""
    request = {"t": "state", "x": x, "y": y, "r": r}
    expect = case.get("expect", {})
    spots = [[dx, dy] for dx, dy, _ in expect.get("floors", [])]
    if spots:
        request["floors"] = spots
    # A chest is asked for by its spot, `chest` = [dx, dy] in the case's expect, when the expect names its slots or limit.
    if "chest" in expect and ("chest_slots" in expect or "chest_bar" in expect):
        request["chest"] = list(expect["chest"])
    # A machine is asked for by its spot too, `machine` = [dx, dy], when the expect names its slots, recipe or settings.
    machine_keys = ("machine_slots", "machine_recipe", "machine_settings", "machine_grid", "machine_requests")
    if "machine" in expect and any(k in expect for k in machine_keys):
        request["machine"] = list(expect["machine"])
    return request


def same_setting(got, want):
    """Whether a setting of the state (`machine_settings`) is the expected one. An empty {} or [] is none: it equals
    an empty value, a missing one, or an empty list or object, whichever the JSON gave."""
    if isinstance(want, (dict, list)) and not want:
        return not got
    return got == want


def same_spot(a, b):
    """Whether two entities (from the state reply) are the same thing in the same place and facing."""
    return (a.get("name") == b.get("name") and a.get("ghost", False) == b.get("ghost", False)
            and a.get("dir") == b.get("dir")
            and abs(a["dx"] - b["dx"]) <= POSITION_TOLERANCE and abs(a["dy"] - b["dy"]) <= POSITION_TOLERANCE)


def without(entities, known):
    """`entities` minus one copy of each entity in `known` (the entities that were there before)."""
    left = list(entities)
    for k in known:
        for i, e in enumerate(left):
            if same_spot(e, k):
                del left[i]
                break
    return left


def entity_matches(want, got):
    """Whether the actual entity `got` is what the expected entry `want` describes.

    Name, dx and dy must match, and ghost (false unless the entry says so). dir, io and mirror are compared
    only where the entry gives them. contents (item name to count) must be equal where the entry gives it;
    an entity with no contents counts as {}. recipe (a name) is compared where the entry gives it, and null
    there means no recipe. marked (for deconstruction) is compared where the entry gives it, false when the
    reply has none. q (the quality) is compared where the entry gives it, "normal" when the reply has none; up (the
    upgrade mark's target, "NAME" or "NAME (QUALITY)") where the entry gives it, "" when the reply has none. health (a fraction of full health) is compared where the entry gives it, within 0.02 or
    the entry's health_within; a reply without one counts as 1. force (a force's name) is compared where the
    entry gives it; a reply without one counts as "player".
    """
    if want["name"] != got.get("name"):
        return False
    if abs(want["dx"] - got["dx"]) > POSITION_TOLERANCE or abs(want["dy"] - got["dy"]) > POSITION_TOLERANCE:
        return False
    if want.get("ghost", False) != got.get("ghost", False):
        return False
    for key in ("dir", "io", "mirror"):
        if key in want and want[key] != got.get(key, False if key == "mirror" else None):
            return False
    if "contents" in want and (want["contents"] or {}) != (got.get("contents") or {}):
        return False
    if "recipe" in want and want["recipe"] != got.get("recipe"):
        return False
    if "marked" in want and bool(want["marked"]) != bool(got.get("marked", False)):
        return False
    if "q" in want and want["q"] != got.get("q", "normal"):
        return False
    if "up" in want and want["up"] != got.get("up", ""):
        return False
    if "health" in want:
        tolerance = want.get("health_within", HEALTH_TOLERANCE)
        if abs(want["health"] - got.get("health", 1)) > tolerance:
            return False
    if "force" in want and want["force"] != got.get("force", "player"):
        return False
    return True


def match_entities(expected, actual):
    """(expected entries with no match, actual entities with no match). Greedy, each actual used once."""
    free = list(actual)
    missing = []
    for want in expected:
        for i, got in enumerate(free):
            if entity_matches(want, got):
                del free[i]
                break
        else:
            missing.append(want)
    return missing, free


def describe(e):
    """A short label for an entity: name, position, and the flags it has."""
    text = f"{e.get('name')} at {e.get('dx')},{e.get('dy')}"
    if "dir" in e:
        text += f" dir {e['dir']}"
    if e.get("ghost"):
        text += " ghost"
    if "io" in e:
        text += f" io {e['io']}"
    if e.get("mirror"):
        text += " mirror"
    if "contents" in e:
        text += " contents " + json.dumps(e["contents"] or {}, sort_keys=True)
    if "recipe" in e:
        text += f" recipe {e['recipe'] or 'none'}"
    if "marked" in e:
        text += " marked" if e["marked"] else " not marked"
    if "q" in e:
        text += f" quality {e['q']}"
    if "up" in e:
        text += f" upgrade {e['up'] or 'none'}"
    if "health" in e:
        text += f" health {e['health']}"
    if "force" in e:
        text += f" force {e['force']}"
    return text


def judge(case, before, after, log_text):
    """The reasons the case fails (an empty list means it passes).

    before and after are the state replies; log_text is the client's log.
    """
    expect = case.get("expect", {})
    reasons = []

    before_entities = before.get("entities") or []
    after_entities = after.get("entities") or []
    if expect.get("new", False):
        after_entities = without(after_entities, before_entities)
    missing, extra = match_entities(expect.get("entities", []), after_entities)
    reasons += [f"missing: {describe(w)}" for w in missing]
    # exact is about the player's entities: the enemy's (which state also lists) are no extras.
    if expect.get("exact", True):
        reasons += [f"extra: {describe(g)}" for g in extra if g.get("force", "player") == "player"]

    # An empty table arrives as [], so these read as {} when empty.
    inv_before = before.get("inventory") or {}
    inv_after = after.get("inventory") or {}
    for name, delta in (expect.get("inventory") or {}).items():
        change = inv_after.get(name, 0) - inv_before.get(name, 0)
        if change != delta:
            reasons.append(f"inventory {name}: changed by {change}, expected {delta}")

    if "cursor" in expect:
        got = after.get("cursor") or ""
        if got != expect["cursor"]:
            reasons.append(f"cursor: {got!r}, expected {expect['cursor']!r}")

    # The quickbar after the script: each named slot (1 to 100) holds the item named, and "" must be empty. The
    # state's quickbar is {"N": NAME} for the filled slots, and [] when there are none.
    got_bar = after.get("quickbar") or {}
    for slot, want in (expect.get("quickbar") or {}).items():
        got = got_bar.get(str(slot), "")
        if got != want:
            reasons.append(f"quickbar {slot}: {got!r}, expected {want!r}")
    # The pages of rows 1 and 2 after the script, as [row 1's page, row 2's page].
    if "quickbar_pages" in expect and after.get("quickbar_pages") != expect["quickbar_pages"]:
        reasons.append(f"quickbar_pages: {after.get('quickbar_pages')}, expected {expect['quickbar_pages']}")

    # The switches of the worn armour after the script: {"robots": 0 or 1, "movement": 0 or 1}.
    if "switches" in expect and after.get("switches") != expect["switches"]:
        reasons.append(f"switches: {after.get('switches')}, expected {expect['switches']}")

    # The character's trash after the script: the whole content by name ({} when empty; a zero count is no item).
    if "trash" in expect:
        got = {k: v for k, v in (after.get("trash") or {}).items() if v}
        want = {k: v for k, v in expect["trash"].items() if v}
        if got != want:
            reasons.append(f"trash: {got}, expected {want}")

    # The main inventory's slots after the script: each named slot N holds [NAME, COUNT], or null when empty. Others
    # are not looked at. The state's slots are {"N": [NAME, COUNT]} for the filled slots.
    got_slots = after.get("slots") or {}
    for slot, want in (expect.get("slots") or {}).items():
        got = got_slots.get(str(slot))
        if want is None and got is not None:
            reasons.append(f"slot {slot}: {got}, expected empty")
        elif want is not None and got != list(want):
            reasons.append(f"slot {slot}: {got}, expected {list(want)}")

    # The chest's slots after the script, as `slots` (null for an empty slot), and its limit as its usable slots.
    got_chest = after.get("chest_slots") or {}
    for slot, want in (expect.get("chest_slots") or {}).items():
        got = got_chest.get(str(slot))
        if want is None and got is not None:
            reasons.append(f"chest slot {slot}: {got}, expected empty")
        elif want is not None and got != list(want):
            reasons.append(f"chest slot {slot}: {got}, expected {list(want)}")
    if "chest_bar" in expect and after.get("chest_bar") != expect["chest_bar"]:
        reasons.append(f"chest_bar: {after.get('chest_bar')}, expected {expect['chest_bar']}")

    # The machine's places after the script: each named role's slots, as {"N": [NAME, COUNT]} or null for an empty
    # place; the places not named are not looked at. The machine's recipe is "" for none. (An inserter's or a
    # splitter's settings are `machine_settings`, judged below.)
    if "machine_slots" in expect:
        got_all = after.get("machine_slots") or {}
        for role, places in expect["machine_slots"].items():
            got_role = got_all.get(role) or {}
            for number, want in places.items():
                got = got_role.get(number)
                if want is None and got is not None:
                    reasons.append(f"machine {role} {number}: {got}, expected empty")
                elif want is not None and got != list(want):
                    reasons.append(f"machine {role} {number}: {got}, expected {list(want)}")
    # A vehicle's logistics (`machine_requests`): the switches named (`on`, `trash_unrequested`), and `requests`, one
    # entry per section in order. Each entry checks the fields it names (`group` "" for none, `active`, `multiplier`,
    # `slots`); the slots are [SLOT, ITEM, MIN, MAX or null] each, as the state gives them.
    if "machine_requests" in expect:
        want_all = expect["machine_requests"]
        got_all = after.get("machine_requests") or {}
        for field in ("on", "trash_unrequested"):
            if field in want_all and got_all.get(field) != want_all[field]:
                reasons.append(f"machine_requests {field}: {got_all.get(field)!r}, expected {want_all[field]!r}")
        if "requests" in want_all:
            got_list = got_all.get("requests") or []
            want_list = want_all["requests"]
            if len(got_list) != len(want_list):
                reasons.append(f"machine_requests: {len(got_list)} sections, expected {len(want_list)}")
            for number, (got, want) in enumerate(zip(got_list, want_list), 1):
                for field, value in want.items():
                    if field == "slots":
                        got_slots = [vehicle_slot(s) for s in got.get("slots") or []]
                        if got_slots != [list(s) for s in value]:
                            reasons.append(f"machine_requests section {number} slots: {got_slots!r}, expected {value!r}")
                    elif got.get(field) != value:
                        reasons.append(f"machine_requests section {number} {field}: {got.get(field)!r}, expected {value!r}")
    if "machine_recipe" in expect and after.get("machine_recipe") != expect["machine_recipe"]:
        reasons.append(f"machine_recipe: {after.get('machine_recipe')!r}, expected {expect['machine_recipe']!r}")
    # A vehicle's equipment (`machine_grid`): each piece as [NAME, X, Y], by row and then column. An empty grid is none.
    if "machine_grid" in expect:
        got_grid = [list(piece) for piece in (after.get("machine_grid") or [])]
        want_grid = [list(piece) for piece in expect["machine_grid"]]
        if got_grid != want_grid:
            reasons.append(f"machine_grid: {got_grid!r}, expected {want_grid!r}")
    # The inserter's, splitter's or turret's settings after the script (`machine_settings`): each field named must equal
    # the reply's (see same_setting). An inserter's are filters ({"N": NAME}, the set ones), use, mode and size; a
    # splitter's are input, output and filter ("" for none); a turret's are targets (the names, in order) and ignore;
    # a pump's is filter ("" for none); a storage tank's or pipe's are fluid ("" for none), amount and pipeline (whole
    # units). Any other field is not looked at.
    if "machine_settings" in expect:
        got_settings = after.get("machine_settings") or {}
        for field, want in expect["machine_settings"].items():
            got = got_settings.get(field)
            if not same_setting(got, want):
                reasons.append(f"machine settings {field}: {got!r}, expected {want!r}")

    # The main inventory's slot filters after the script: each named slot's item, or null for no filter.
    got_filters = after.get("filters") or {}
    for slot, want in (expect.get("filters") or {}).items():
        got = got_filters.get(str(slot))
        if got != want:
            reasons.append(f"filter {slot}: {got!r}, expected {want!r}")

    # The blueprints, planners and books in the main inventory after the script: each named slot's text (the capture
    # mod's plan_text, a book with its pages), or null for none.
    got_plans = after.get("plans") or {}
    for slot, want in (expect.get("plans") or {}).items():
        got = got_plans.get(str(slot))
        if got != want:
            reasons.append(f"plan {slot}: {got!r}, expected {want!r}")

    # The character's crafting queue after the script: the whole list, in order, as [NAME, COUNT, PREREQUISITE]
    # (the entry being made first). An empty queue arrives as [] or {}.
    if "queue" in expect:
        got = [list(entry) for entry in (after.get("queue") or [])]
        want = [list(entry) for entry in expect["queue"]]
        if got != want:
            reasons.append(f"queue: {got}, expected {want}")

    # The character's selected gun by name after the script ("" when there is none).
    if "gun" in expect:
        got = after.get("gun") or ""
        if got != expect["gun"]:
            reasons.append(f"gun: {got!r}, expected {expect['gun']!r}")

    # The player's character after the script is another one (it died and respawned): a new unit number, and one.
    if expect.get("respawned", False):
        was, now = before.get("character") or 0, after.get("character") or 0
        if not now or now == was:
            reasons.append(f"respawned: character {now} after, {was} before: no new one")

    # Where the character stands after the script: tiles from `at`, within `within` tiles on each axis.
    if "stands" in expect:
        want, got = expect["stands"], after.get("stands")
        if not got or any(abs(got[k] - want[k]) > want["within"] for k in ("dx", "dy")):
            reasons.append(f"stands: {got}, expected {want}")

    # Each floor spot: the tile name there after the script, in the order of the spots (the state's `floors`).
    got_floors = after.get("floors") or []
    for i, (dx, dy, name) in enumerate(expect.get("floors", [])):
        actual = got_floors[i] if i < len(got_floors) else None
        if actual != name:
            reasons.append(f"floor at {dx},{dy}: {actual!r}, expected {name!r}")

    lines = log_text.splitlines()
    start = next((i for i, line in enumerate(lines) if START in line), None)
    if start is None:
        reasons.append("script never started")
    else:
        tail = "\n".join(lines[start + 1:])
        reasons += [f"log: no {s!r} after {START!r}" for s in expect.get("log", []) if s not in tail]
        if "hand" in expect:
            got = client_hand(lines[start + 1:])
            if got != expect["hand"]:
                reasons.append(f"hand: {got!r}, expected {expect['hand']!r}")
    return reasons


def client_hand(lines):
    """The client's hand at the end, from its last `hand: ITEM (N in the inventory)` or `hand: empty` log line:
    the item's name ("name (quality)" for an item of another quality), or "" when empty (the client starts empty, so no
    line means empty too). The client keeps its hand itself, so the game's cursor stays empty."""
    hand = ""
    for line in lines:
        _, sep, rest = line.partition("] hand: ")
        rest = rest.strip()
        if not sep or rest in ("flipped", "unflipped"):
            continue
        hand = "" if rest == "empty" else rest.rsplit(" (", 1)[0]
    return hand


def setup_verdict(case, reply, outcome):
    """What a case comes to when its `setup_done` reply says it can't go on, else None. What it needs goes first: in a
    game without the quality mod the setup of a quality case is always missing something."""
    need = missing_need(case, reply)
    if need:
        return skipped(need)
    # A scene that isn't as the case says proves nothing.
    if reply.get("missing"):
        return outcome([f"error: setup missing: {', '.join(map(str, reply['missing']))}"])
    return None


def missing_need(case, reply):
    """The `needs` of a case that the reply says aren't there, or None. `needs` is "quality" for a case that needs the
    quality mod: the setup and state replies carry "quality": 1 when it is active."""
    if case.get("needs") == "quality" and not reply.get("quality"):
        return "quality"
    return None


def outcome(reasons):
    """The verdict for results.json."""
    return {"pass": not reasons, "reasons": reasons}


def skipped(need):
    """The verdict of a case whose `needs` aren't there: it neither passes nor fails, and is counted apart."""
    return {"pass": True, "status": "skipped", "reasons": [], "needs": need}


def run_case(args, case, folder):
    """Plays one case and judges it; returns its verdict (see outcome)."""
    folder.mkdir(parents=True, exist_ok=True)
    args.at = case["at"]
    args.zoom = float(case.get("zoom", 1))
    x, y = (float(v) for v in args.at.split(","))
    cx, cy = math.floor(x), math.floor(y)
    r = radius(case)

    capture.move_player(args)
    setup = case.get("setup")
    if setup:
        reply = capture.request(args, setup_request(setup, x, y), ("setup_done", "shot_error"))
        if reply["t"] == "shot_error":
            return outcome([f"error: setup failed: {reply.get('error')}"])
        verdict = setup_verdict(case, reply, outcome)
        if verdict:
            return verdict
    time.sleep(0.5)  # the bridge sends the new entities

    before = capture.request(args, state_request(case, x, y, r), ("state", "shot_error"))
    if before["t"] != "state":
        return outcome([f"error: state failed: {before.get('error')}"])
    need = missing_need(case, before)
    if need:
        return skipped(need)

    steps = [{"wait_ms": 1000}] + [in_tiles(s, cx, cy) for s in case["auto"]] + [{"wait_ms": 1500}, {"exit": True}]
    script = folder / "script.json"
    script.write_text(json.dumps({"steps": steps}, indent=1) + "\n")

    cmd = [
        "gamescope", *CLIENT_WINDOW, "--", args.client, "--bridge", str(args.port), "--factorio", str(args.factorio),
        "--zoom", str(args.zoom), "--input-script", str(script.resolve()),
        "--exit-after", str(args.client_timeout),
    ]
    if case.get("window"):
        cmd += ["--window-size", case["window"]]
    capture.log("client: " + " ".join(map(str, cmd)))
    with open(folder / "client.log", "w") as client_log:
        proc = subprocess.Popen(cmd, stdout=client_log, stderr=subprocess.STDOUT, start_new_session=True)
        code = None
        try:
            code = proc.wait(timeout=args.client_timeout + 30)
        except subprocess.TimeoutExpired:
            pass
        finally:
            # The client's group (gamescope and the client), on a timeout, Ctrl-C, or a client left behind.
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.wait()
        if code is None:
            (folder / "state.json").write_text(json.dumps({"before": before}, indent=1) + "\n")
            return outcome(["error: client timed out"])

    time.sleep(1.0)  # the game acts on the last commands
    after = capture.request(args, state_request(case, x, y, r), ("state", "shot_error"))
    (folder / "state.json").write_text(json.dumps({"before": before, "after": after}, indent=1) + "\n")
    if after["t"] != "state":
        return outcome([f"error: state failed: {after.get('error')}"])

    reasons = judge(case, before, after, (folder / "client.log").read_text(errors="replace"))
    if code != 0:
        reasons.insert(0, f"error: client exited with {code}")
    return outcome(reasons)


def main():
    args = parse_args()
    spec = json.loads(args.cases_file.read_text())
    chosen = select_cases(spec, args.cases)
    if not chosen:
        print(f"no case in {args.cases_file} has `auto` yet; nothing to run")
        return

    out = args.out or capture.CACHE / "auto" / time.strftime("%Y%m%d-%H%M%S")
    out.mkdir(parents=True, exist_ok=True)
    results = {}
    with capture.session(args):
        # All the scenes, whichever cases run, so the world is the same for a case either way.
        for scene in spec.get("scenes", []):
            capture.paint_scene(args, scene["name"], scene["at"])
        for i, case in enumerate(chosen, 1):
            capture.log(f"[{i}/{len(chosen)}] {case['name']}")
            results[case["name"]] = run_case(args, case, out / case["name"])
            verdict = results[case["name"]]
            if verdict.get("status") == "skipped":
                print(f"SKIP {case['name']} (needs {verdict['needs']})")
            elif verdict["pass"]:
                print(f"PASS {case['name']}")
            else:
                print(f"FAIL {case['name']}: {'; '.join(verdict['reasons'])}")
            # After each case, so a run cut short still leaves what it found.
            (out / "results.json").write_text(json.dumps(results, indent=1) + "\n")

    failed = [n for n, v in results.items() if not v["pass"]]
    skips = [n for n, v in results.items() if v.get("status") == "skipped"]
    print(f"\n{len(results) - len(failed) - len(skips)} passed, {len(failed)} failed, {len(skips)} skipped; "
          f"results in {out / 'results.json'}")
    sys.exit(1 if failed else 0)


def setup_request(setup, x, y):
    """The `setup` request for a case's `setup` at (x, y). Its entries, such as a `place` entry's `insert`, go to the
    bridge as the case gives them."""
    return dict(setup, t="setup", x=x, y=y)


def self_test():
    """Plain asserts on judge() with small hand-made replies."""

    # A case's place entry with insert reaches the bridge's setup request unchanged, so a chest is filled.
    place = {"name": "iron-chest", "dx": 1, "dy": 0, "insert": [["iron-plate", 20]]}
    request = setup_request({"clear": 4, "place": [place]}, 10.0, -3.0)
    assert request == {"clear": 4, "place": [place], "t": "setup", "x": 10.0, "y": -3.0}, request
    assert request["place"][0]["insert"] == [["iron-plate", 20]]

    def ent(name, dx, dy, dir=0, ghost=False, **extra):
        return dict(name=name, type="entity", ghost=ghost, dx=dx, dy=dy, dir=dir, **extra)

    def reply(entities=(), inventory=None, cursor=""):
        return {"t": "state", "entities": list(entities), "inventory": inventory or [], "cursor": cursor}

    belt = ent("transport-belt", 0.5, 0.5, dir=4)
    pole = ent("small-electric-pole", -2.5, 1.5)
    belt_expect = {"name": "transport-belt", "dx": 0.5, "dy": 0.5, "dir": 4}
    pole_expect = {"name": "small-electric-pole", "dx": -2.5, "dy": 1.5}
    started = f"{START}\nscript: press build\n"

    # A pass: the belt is there, and nothing else.
    case = {"expect": {"entities": [belt_expect]}}
    assert judge(case, reply(), reply([belt]), started) == []

    # A missing entity.
    reasons = judge(case, reply(), reply(), started)
    assert any(r.startswith("missing:") for r in reasons), reasons

    # An extra entity fails when exact (the default).
    reasons = judge(case, reply(), reply([belt, pole]), started)
    assert any(r.startswith("extra:") for r in reasons), reasons

    # Nothing is extra when exact is false.
    loose = {"expect": {"entities": [belt_expect], "exact": False}}
    assert judge(loose, reply(), reply([belt, pole]), started) == []

    # new leaves out what was there before; without new the old belt is an extra.
    fresh = {"expect": {"entities": [pole_expect], "new": True}}
    assert judge(fresh, reply([belt]), reply([belt, pole]), started) == []
    assert any(r.startswith("extra:") for r in judge(dict(fresh, expect={"entities": [pole_expect]}),
                                                      reply([belt]), reply([belt, pole]), started))

    # An empty inventory (as []) reads as nothing, so a delta of 0 passes.
    zero = {"expect": {"inventory": {"coal": 0}}}
    assert judge(zero, reply(), reply(), started) == []

    # The inventory's change must equal the delta.
    gain = {"expect": {"inventory": {"iron-plate": 5}}}
    assert judge(gain, reply(inventory={"iron-plate": 0}), reply(inventory={"iron-plate": 5}), started) == []
    reasons = judge({"expect": {"inventory": {"iron-plate": 4}}}, reply(), reply(inventory={"iron-plate": 5}),
                    started)
    assert any("iron-plate" in r for r in reasons), reasons

    # A log substring missing after the start line fails; one there after it passes.
    logged = {"expect": {"log": ["script: build"]}}
    assert any("script: build" in r for r in judge(logged, reply(), reply(), started))
    assert judge(logged, reply(), reply(), f"script: build\n{started}") != []
    assert judge(logged, reply(), reply(), f"{started}script: build ok\n") == []

    # No start line at all.
    assert judge({}, reply(), reply(), "nothing here") == ["script never started"]

    # A ghost must be asked for; a real entity doesn't match an expected ghost.
    ghost = {"expect": {"entities": [dict(belt_expect, ghost=True)]}}
    assert any(r.startswith("missing:") for r in judge(ghost, reply(), reply([belt]), started))

    # An expected contents must equal the entity's; an entity with none counts as {}.
    chest_want = {"name": "steel-chest", "dx": 0.5, "dy": 0.5}
    chest = ent("steel-chest", 0.5, 0.5)
    stocked = dict(chest, contents={"explosives": 50})
    assert judge({"expect": {"entities": [dict(chest_want, contents={"explosives": 50})]}},
                 reply(), reply([stocked]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, contents={"explosives": 49})]}},
                 reply(), reply([stocked]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, contents={})]}}, reply(), reply([chest]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, contents={})]}}, reply(), reply([stocked]), started) != []
    # Without contents in the entry, the entity's contents are not looked at.
    assert judge({"expect": {"entities": [chest_want]}}, reply(), reply([stocked]), started) == []
    # The client's hand, from its log.
    case = {"expect": {"entities": [], "hand": "transport-belt"}}
    log = f"{START}\n[t INFO  unleashed] hand: transport-belt (5 in the inventory)\n"
    assert judge(case, reply(), reply(), log) == []
    assert judge(case, reply(), reply(), log + "[t INFO  unleashed] hand: empty\n") == ["hand: '', expected 'transport-belt'"]
    assert judge(case, reply(), reply(), log + "[t INFO  unleashed] hand: flipped\n") == []

    # A recipe is compared where the entry gives it; null means none, and an entity without one has none.
    machine = ent("assembling-machine-2", 0.5, 0.5, recipe="iron-gear-wheel")
    bare = ent("assembling-machine-2", 0.5, 0.5)
    machine_want = {"name": "assembling-machine-2", "dx": 0.5, "dy": 0.5}
    gear = {"expect": {"entities": [dict(machine_want, recipe="iron-gear-wheel")], "exact": False}}
    assert judge(gear, reply(), reply([machine]), started) == []
    assert judge(gear, reply(), reply([bare]), started) != []
    assert judge(gear, reply(), reply([ent("assembling-machine-2", 0.5, 0.5, recipe="copper-cable")]), started) != []
    no_recipe = {"expect": {"entities": [dict(machine_want, recipe=None)]}}
    assert judge(no_recipe, reply(), reply([bare]), started) == []
    assert judge(no_recipe, reply(), reply([machine]), started) != []
    # Floors: the names at the spots, in order; a missing one reads as None.
    floors = {"expect": {"floors": [[4, -4, "concrete"], [0, -3, "grass-1"]]}}
    assert judge(floors, reply(), dict(reply(), floors=["concrete", "grass-1"]), started) == []
    assert judge(floors, reply(), dict(reply(), floors=["grass-1", "grass-1"]), started) == [
        "floor at 4,-4: 'grass-1', expected 'concrete'"]
    assert judge(floors, reply(), reply(), started) == [
        "floor at 4,-4: None, expected 'concrete'", "floor at 0,-3: None, expected 'grass-1'"]
    # The state asks for the spots, and only when there are some.
    assert state_request(floors, -200.0, -280.0, 12) == {"t": "state", "x": -200.0, "y": -280.0, "r": 12,
                                                         "floors": [[4, -4], [0, -3]]}
    assert state_request({"expect": {}}, -200.0, -280.0, 12) == {"t": "state", "x": -200.0, "y": -280.0, "r": 12}
    # A vehicle's logistics are judged field by field: its switches, and each section's group, switch, multiplier and
    # slots (a slot's max is None when the state leaves it out). A trash slot is a machine slot named "vtrash".
    veh = {"expect": {"machine": [0, 0], "machine_requests": {"on": True, "requests": [
        {"group": "Ammo", "multiplier": 2, "slots": [[1, "iron-plate", 50, 100], [3, "pipe", 0, None]]}]}}}
    assert state_request(veh, 1.0, 2.0, 5)["machine"] == [0, 0], "a vehicle's requests ask for its spot"
    got_veh = {"on": True, "trash_unrequested": False, "requests": [{"group": "Ammo", "active": True, "multiplier": 2.0,
        "slots": [{"slot": 1, "item": "iron-plate", "min": 50, "max": 100}, {"slot": 3, "item": "pipe", "min": 0}]}]}
    assert judge(veh, reply(), dict(reply(), machine_requests=got_veh), started) == []
    assert judge(veh, reply(), dict(reply(), machine_requests=dict(got_veh, on=False)), started) != []
    assert judge(veh, reply(), dict(reply(), machine_requests=dict(got_veh, requests=[])), started) != []
    max_off = dict(got_veh, requests=[dict(got_veh["requests"][0], slots=[
        {"slot": 1, "item": "iron-plate", "min": 50, "max": 99}, {"slot": 3, "item": "pipe", "min": 0}])])
    assert judge(veh, reply(), dict(reply(), machine_requests=max_off), started) != [], "a maximum is compared"
    vtrash = {"expect": {"machine_slots": {"vtrash": {"1": ["pipe", 8]}}}}
    assert judge(vtrash, reply(), dict(reply(), machine_slots={"vtrash": {"1": ["pipe", 8]}}), started) == []
    # A machine is asked for by its spot when the expect names its slots or recipe, and not otherwise.
    machine_case = {"expect": {"machine": [-3, -3], "machine_recipe": ""}}
    assert state_request(machine_case, 1.0, 2.0, 5)["machine"] == [-3, -3]
    assert "machine" not in state_request({"expect": {"machine": [-3, -3]}}, 1.0, 2.0, 5)
    # An inserter's settings: each field named must equal the reply's; an empty one is none.
    ins = {"expect": {"machine": [0, 0], "machine_settings": {"use": True, "size": 2, "filters": {"1": "iron-plate"}}}}
    ins_got = {"use": True, "size": 2, "filters": {"1": "iron-plate"}, "mode": "whitelist"}
    assert state_request(ins, 1.0, 2.0, 5)["machine"] == [0, 0], "asked for by its spot"
    assert judge(ins, reply(), dict(reply(), machine_settings=ins_got), started) == []
    assert judge(ins, reply(), dict(reply(), machine_settings=dict(ins_got, size=3)), started) != []
    assert judge(ins, reply(), dict(reply(), machine_settings=dict(ins_got, filters={"1": "iron-plate", "2": "gear"})),
                 started) != [], "a filter set that is not expected is wrong"
    assert judge(ins, reply(), reply(), started) != [], "no settings: the named fields are missing"
    no_filters = {"expect": {"machine": [0, 0], "machine_settings": {"filters": {}, "use": False}}}
    assert judge(no_filters, reply(), dict(reply(), machine_settings={"filters": [], "use": False}), started) == []
    spl = {"expect": {"machine": [0, 0], "machine_settings": {"input": "left", "output": "none", "filter": ""}}}
    assert judge(spl, reply(), dict(reply(), machine_settings={"input": "left", "output": "none", "filter": ""}),
                 started) == []
    assert judge(spl, reply(), dict(reply(), machine_settings={"input": "left", "output": "left", "filter": ""}),
                 started) != []
    assert same_setting({}, []) and same_setting(None, {}) and not same_setting(None, {"1": "gear"})
    tgt = {"expect": {"machine": [0, 0], "machine_settings": {"targets": ["small-biter"], "ignore": True}}}
    tgt_got = {"targets": ["small-biter"], "ignore": True}
    assert judge(tgt, reply(), dict(reply(), machine_settings=tgt_got), started) == []
    longer = dict(tgt_got, targets=["small-biter", "medium-biter"])
    assert judge(tgt, reply(), dict(reply(), machine_settings=longer), started) != [], "the list is compared whole"
    assert judge(tgt, reply(), dict(reply(), machine_settings=dict(tgt_got, ignore=False)), started) != []
    no_targets = {"expect": {"machine": [0, 0], "machine_settings": {"targets": [], "ignore": False}}}
    assert judge(no_targets, reply(), dict(reply(), machine_settings={"targets": {}, "ignore": False}), started) == []
    pump = {"expect": {"machine": [0, 0], "machine_settings": {"filter": "water"}}}
    assert judge(pump, reply(), dict(reply(), machine_settings={"filter": "water"}), started) == []
    assert judge(pump, reply(), dict(reply(), machine_settings={"filter": ""}), started) != []
    tank = {"expect": {"machine": [0, 0], "machine_settings": {"fluid": "water", "amount": 12, "pipeline": 0}}}
    assert judge(tank, reply(), dict(reply(), machine_settings={"fluid": "water", "amount": 12, "pipeline": 0}),
                 started) == []
    assert judge(tank, reply(), dict(reply(), machine_settings={"fluid": "water", "amount": 11, "pipeline": 0}),
                 started) != [], "an amount that is not the expected one"
    assert judge(tank, reply(), dict(reply(), machine_settings={"fluid": "", "amount": 12, "pipeline": 0}),
                 started) != [], "a fluid that is not there"
    gear_in = {"expect": {"machine": [0, 0], "machine_slots": {"input": {"1": ["iron-plate", 10]}}}}
    assert judge(gear_in, reply(), dict(reply(), machine_slots={"input": {"1": ["iron-plate", 10]}}), started) == []
    assert judge(gear_in, reply(), dict(reply(), machine_slots={"input": {"1": ["iron-plate", 9]}}), started) != []
    assert judge(gear_in, reply(), reply(), started) != [], "a place that is missing is empty, not 10 plates"
    empty_out = {"expect": {"machine_slots": {"output": {"1": None}}, "machine_recipe": None}}
    assert judge(empty_out, reply(), dict(reply(), machine_slots={"output": {}}, machine_recipe=""), started) != []
    assert judge({"expect": {"machine_recipe": ""}}, reply(), dict(reply(), machine_recipe=""), started) == []
    # A vehicle's grid is compared piece by piece, in the order the reply sends (row, then column); {} is none.
    grid = {"expect": {"machine": [0, 0], "machine_grid": [["solar-panel-equipment", 0, 0], ["battery", 2, 0]]}}
    grid_got = [["solar-panel-equipment", 0, 0], ["battery", 2, 0]]
    assert judge(grid, reply(), dict(reply(), machine_grid=grid_got), started) == []
    assert judge(grid, reply(), dict(reply(), machine_grid=grid_got[:1]), started) != []
    assert judge(grid, reply(), dict(reply(), machine_grid=[["battery", 2, 0], grid_got[0]]), started) != []
    assert judge({"expect": {"machine": [0, 0], "machine_grid": []}}, reply(), dict(reply(), machine_grid={}),
                 started) == [], "an empty grid is {} in the reply"
    # Without recipe in the entry, the entity's recipe is not looked at.
    assert judge({"expect": {"entities": [machine_want]}}, reply(), reply([machine]), started) == []
    # marked is compared where the entry gives it; a reply without it counts as not marked.
    marked_want = dict(chest_want, marked=True)
    marked_chest = dict(chest, marked=True)
    assert judge({"expect": {"entities": [marked_want]}}, reply(), reply([marked_chest]), started) == []
    assert judge({"expect": {"entities": [marked_want]}}, reply(), reply([chest]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, marked=False)]}}, reply(), reply([chest]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, marked=False)]}}, reply(), reply([marked_chest]),
                 started) != []
    assert judge({"expect": {"entities": [chest_want]}}, reply(), reply([marked_chest]), started) == []
    assert describe(marked_chest) == "steel-chest at 0.5,0.5 dir 0 marked"
    # q is compared where the entry gives it: "normal" is none, and a reply without q is normal.
    rare_chest = dict(chest, q="rare")
    assert judge({"expect": {"entities": [dict(chest_want, q="rare")]}}, reply(), reply([rare_chest]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, q="rare")]}}, reply(), reply([chest]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, q="normal")]}}, reply(), reply([chest]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, q="normal")]}}, reply(), reply([rare_chest]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, q="uncommon")]}}, reply(), reply([rare_chest]),
                 started) != [], "another quality is wrong"
    assert judge({"expect": {"entities": [chest_want]}}, reply(), reply([rare_chest]), started) == []
    # up is compared where the entry gives it: "" is no mark, and the target's name is named with its quality.
    up_chest = dict(chest, up="steel-chest (rare)")
    up_want = dict(chest_want, up="steel-chest (rare)")
    assert judge({"expect": {"entities": [up_want]}}, reply(), reply([up_chest]), started) == []
    assert judge({"expect": {"entities": [up_want]}}, reply(), reply([chest]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, up="steel-chest")]}}, reply(), reply([up_chest]),
                 started) != [], "the quality of the target is part of it"
    assert judge({"expect": {"entities": [dict(chest_want, up="")]}}, reply(), reply([chest]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, up="")]}}, reply(), reply([up_chest]), started) != []
    assert judge({"expect": {"entities": [chest_want]}}, reply(), reply([up_chest]), started) == []
    assert describe(dict(chest, q="rare", up="steel-chest (rare)")) == (
        "steel-chest at 0.5,0.5 dir 0 quality rare upgrade steel-chest (rare)")
    # health is compared where the entry gives it, within 0.02; a reply without one counts as 1.
    damaged = dict(chest, health=0.4)
    assert judge({"expect": {"entities": [dict(chest_want, health=0.4)]}}, reply(), reply([damaged]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, health=0.41)]}}, reply(), reply([damaged]), started) == []
    assert judge({"expect": {"entities": [dict(chest_want, health=0.45)]}}, reply(), reply([damaged]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, health=0.4)]}}, reply(), reply([chest]), started) != []
    assert judge({"expect": {"entities": [dict(chest_want, health=1)]}}, reply(), reply([chest]), started) == []
    # health_within widens the tolerance where the entry gives it.
    widened = {"expect": {"entities": [dict(chest_want, health=0.54, health_within=0.08)]}}
    assert judge(widened, reply(), reply([dict(chest, health=0.47)]), started) == []
    assert judge(widened, reply(), reply([damaged]), started) != []
    # Without health in the entry, the entity's health is not looked at.
    assert judge({"expect": {"entities": [chest_want]}}, reply(), reply([damaged]), started) == []
    assert describe(damaged) == "steel-chest at 0.5,0.5 dir 0 health 0.4"
    # force is compared where the entry gives it; a reply without one counts as player.
    turret_want = {"name": "gun-turret", "dx": 0.5, "dy": 0.5}
    turret = ent("gun-turret", 0.5, 0.5)
    foe = dict(turret, force="enemy")
    assert judge({"expect": {"entities": [dict(turret_want, force="enemy")]}}, reply(), reply([foe]), started) == []
    assert judge({"expect": {"entities": [dict(turret_want, force="enemy")]}}, reply(), reply([turret]), started) != []
    assert judge({"expect": {"entities": [dict(turret_want, force="player")]}}, reply(), reply([turret]), started) == []
    assert judge({"expect": {"entities": [dict(turret_want, force="player")]}}, reply(), reply([foe]), started) != []
    assert judge({"expect": {"entities": [turret_want]}}, reply(), reply([turret]), started) == []
    assert describe(foe) == "gun-turret at 0.5,0.5 dir 0 force enemy"
    # exact leaves out the enemy's entities; the player's are still extras.
    assert judge({"expect": {"entities": []}}, reply(), reply([foe]), started) == []
    assert judge({"expect": {"entities": []}}, reply(), reply([turret]), started) != []
    # gun: the selected gun's name after the script; a reply without one is "".
    armed = dict(reply(), gun="submachine-gun")
    assert judge({"expect": {"gun": "submachine-gun"}}, reply(), armed, started) == []
    assert judge({"expect": {"gun": "shotgun"}}, reply(), armed, started) == [
        "gun: 'submachine-gun', expected 'shotgun'"]
    assert judge({"expect": {"gun": "shotgun"}}, reply(), reply(), started) == ["gun: '', expected 'shotgun'"]
    assert judge({"expect": {}}, reply(), armed, started) == []
    # respawned: the character after the script is another one, and there is one.
    respawned = {"expect": {"respawned": True}}
    assert judge(respawned, dict(reply(), character=5), dict(reply(), character=6), started) == []
    assert judge(respawned, dict(reply(), character=5), dict(reply(), character=5), started) == [
        "respawned: character 5 after, 5 before: no new one"]
    assert judge(respawned, dict(reply(), character=5), reply(), started) == [
        "respawned: character 0 after, 5 before: no new one"]
    # stands: the character's place after the script, within the entry's tolerance on both axes; none fails.
    stands = {"expect": {"stands": {"dx": -3, "dy": 0, "within": 0.1}}}
    assert judge(stands, reply(), dict(reply(), stands={"dx": -2.95, "dy": 0.05}), started) == []
    assert judge(stands, reply(), dict(reply(), stands={"dx": -3, "dy": 0.2}), started) != []
    assert judge(stands, reply(), reply(), started) != []
    assert judge({"expect": {}}, dict(reply(), character=5), reply(), started) == []
    # The quickbar: a named slot holds its item, "" must be empty; no quickbar is [] (or none at all).
    bar = {"expect": {"quickbar": {"1": "", "2": "transport-belt"}}}
    assert judge(bar, reply(), dict(reply(), quickbar={"1": "transport-belt", "2": "transport-belt"}), started) == [
        "quickbar 1: 'transport-belt', expected ''"]
    assert judge(bar, reply(), dict(reply(), quickbar={"2": "transport-belt"}), started) == []
    assert judge(bar, reply(), dict(reply(), quickbar=[]), started) == ["quickbar 2: '', expected 'transport-belt'"]
    assert judge(bar, reply(), reply(), started) == ["quickbar 2: '', expected 'transport-belt'"]
    # The pages of rows 1 and 2 are compared as they are named.
    pages = {"expect": {"quickbar_pages": [2, 1]}}
    assert judge(pages, reply(), dict(reply(), quickbar_pages=[2, 1]), started) == []
    assert judge(pages, reply(), dict(reply(), quickbar_pages=[1, 2]), started) == [
        "quickbar_pages: [1, 2], expected [2, 1]"]
    assert judge(pages, reply(), reply(), started) == ["quickbar_pages: None, expected [2, 1]"]
    switches = {"expect": {"switches": {"robots": 0, "movement": 1}}}
    assert judge(switches, reply(), dict(reply(), switches={"robots": 0, "movement": 1}), started) == []
    assert len(judge(switches, reply(), dict(reply(), switches={"robots": 1, "movement": 1}), started)) == 1
    assert len(judge(switches, reply(), reply(), started)) == 1
    # The trash is the whole content by name: a zero count is no item, and an empty trash is {} (or []).
    trash_want = {"expect": {"trash": {"iron-plate": 120}}}
    assert judge(trash_want, reply(), dict(reply(), trash={"iron-plate": 120}), started) == []
    assert judge(trash_want, reply(), dict(reply(), trash={"iron-plate": 100}), started) == [
        "trash: {'iron-plate': 100}, expected {'iron-plate': 120}"]
    assert judge(trash_want, reply(), dict(reply(), trash={"iron-plate": 120, "stone": 1}), started) != []
    assert judge({"expect": {"trash": {}}}, reply(), dict(reply(), trash=[]), started) == []
    assert judge({"expect": {"trash": {"stone": 0}}}, reply(), dict(reply(), trash=[]), started) == []
    # Slots: a named slot is [NAME, COUNT], or null for empty; the others are not looked at.
    slots_want = {"expect": {"slots": {"2": ["inserter", 4], "11": None}}}
    got_slots = dict(reply(), slots={"2": ["inserter", 4], "1": ["transport-belt", 10]})
    assert judge(slots_want, reply(), got_slots, started) == []
    assert judge(slots_want, reply(), dict(reply(), slots={"2": ["inserter", 7]}), started) == [
        "slot 2: ['inserter', 7], expected ['inserter', 4]"]
    crowded = dict(reply(), slots={"2": ["inserter", 4], "11": ["inserter", 1]})
    assert judge(slots_want, reply(), crowded, started) == ["slot 11: ['inserter', 1], expected empty"]
    assert judge(slots_want, reply(), dict(reply(), slots=[]), started) == ["slot 2: None, expected ['inserter', 4]"]
    # Filters: the named slot's item, or null for no filter.
    filters_want = {"expect": {"filters": {"3": "burner-mining-drill", "4": None}}}
    assert judge(filters_want, reply(), dict(reply(), filters={"3": "burner-mining-drill"}), started) == []
    wrong_filter = dict(reply(), filters={"3": "burner-mining-drill", "4": "wood"})
    assert judge(filters_want, reply(), wrong_filter, started) == ["filter 4: 'wood', expected None"]
    assert judge(filters_want, reply(), dict(reply(), filters=[]), started) == [
        "filter 3: None, expected 'burner-mining-drill'"]
    # Plans: the named slot's blueprint, planner or book as text, or null for none.
    plans_want = {"expect": {"plans": {"1": "blueprint-book[*blueprint:Belts, -, upgrade-planner]", "2": None}}}
    plans_got = {"1": "blueprint-book[*blueprint:Belts, -, upgrade-planner]"}
    assert judge(plans_want, reply(), dict(reply(), plans=plans_got), started) == []
    assert judge(plans_want, reply(), dict(reply(), plans=dict(plans_got, **{"2": "blueprint"})), started) == [
        "plan 2: 'blueprint', expected None"]
    assert len(judge(plans_want, reply(), dict(reply(), plans=[]), started)) == 1
    # The crafting queue is the whole list, in order: name, count and prerequisite each count; empty is [] or {}.
    queue_want = {"expect": {"queue": [["iron-gear-wheel", 1, True], ["transport-belt", 1, False]]}}
    queue_got = [["iron-gear-wheel", 1, True], ["transport-belt", 1, False]]
    assert judge(queue_want, reply(), dict(reply(), queue=queue_got), started) == []
    assert judge(queue_want, reply(), dict(reply(), queue=[["iron-gear-wheel", 2, True], ["transport-belt", 1, False]]),
                 started) == ["queue: [['iron-gear-wheel', 2, True], ['transport-belt', 1, False]], "
                              "expected [['iron-gear-wheel', 1, True], ['transport-belt', 1, False]]"]
    swapped = [["transport-belt", 1, False], ["iron-gear-wheel", 1, True]]
    assert judge(queue_want, reply(), dict(reply(), queue=swapped), started) != [], "the order counts"
    assert judge({"expect": {"queue": []}}, reply(), dict(reply(), queue=[]), started) == []
    assert judge({"expect": {"queue": []}}, reply(), dict(reply(), queue={}), started) == []
    assert judge({"expect": {"queue": []}}, reply(), dict(reply(), queue=queue_got), started) != []
    # A chest's state request is asked for by its spot when the expect names its slots or limit; nothing else is.
    assert state_request({"expect": {"chest": [-3, -3], "chest_slots": {"1": None}}}, 1.0, 2.0, 5)["chest"] == [-3, -3]
    assert "chest" not in state_request({"expect": {"chest_bar": 3}}, 1.0, 2.0, 5)
    chest_case = {"expect": {"chest_slots": {"1": ["iron-plate", 60], "2": None}, "chest_bar": 2}}
    right = dict(reply(), chest_slots={"1": ["iron-plate", 60]}, chest_bar=2)
    assert judge(chest_case, reply(), right, started) == [], "the chest as expected"
    assert judge(chest_case, reply(), dict(reply(), chest_slots={}, chest_bar=32), started) == [
        "chest slot 1: None, expected ['iron-plate', 60]", "chest_bar: 32, expected 2"], "a chest that is empty"
    # A screenshot step is the client's own: it passes through unchanged, with its file name.
    assert in_tiles({"shot": "after.png"}, 3, -4) == {"shot": "after.png"}
    assert in_tiles({"mouse": [1, 2]}, 3, -4) == {"mouse": [4.5, -1.5]}
    # Items of another quality are named "name (quality)": the hand's log cuts at the last " (", so both forms read.
    assert client_hand([f"{START}", "[t INFO  unleashed] hand: transport-belt (5 in the inventory)"]) == "transport-belt"
    assert client_hand(["[t INFO  unleashed] hand: transport-belt (uncommon) (5 in the inventory)"]) == \
        "transport-belt (uncommon)"
    assert client_hand(["[t INFO  unleashed] hand: transport-belt (uncommon) (5 in the inventory)",
                        "[t INFO  unleashed] hand: empty"]) == ""
    # An expected item of another quality is compared as its name reads: the inventory's change by that name.
    rare_gain = {"expect": {"inventory": {"iron-plate (rare)": 3}}}
    assert judge(rare_gain, reply(inventory={}), reply(inventory={"iron-plate (rare)": 3}), started) == []
    assert judge(rare_gain, reply(inventory={}), reply(inventory={"iron-plate": 3}), started) != []
    # `needs` "quality" skips a case when the reply has no "quality": 1, and never fails it.
    needy = {"needs": "quality", "expect": {}}
    assert missing_need(needy, reply()) == "quality"
    assert missing_need(needy, dict(reply(), quality=1)) is None
    assert missing_need({"expect": {}}, reply()) is None, "a case without needs is never skipped"
    short = {"missing": ["iron-plate (uncommon)"]}
    assert setup_verdict(needy, short, list)["status"] == "skipped", "a missing need comes before a missing item"
    assert setup_verdict(needy, dict(short, quality=1), list) == ["error: setup missing: iron-plate (uncommon)"]
    assert setup_verdict(needy, {"quality": 1}, list) is None
    assert skipped("quality") == {"pass": True, "status": "skipped", "reasons": [], "needs": "quality"}
    # A filter with no item is named "(epic)", or "(> epic)" with another comparator; a request names its quality and
    # comparator in its item: "iron-plate (≥ uncommon)", whose minimum is 0 and maximum none.
    epic = {"expect": {"machine": [0, 0], "machine_settings": {"use": True, "filters": {"1": "(epic)"}}}}
    got_epic = {"use": True, "filters": {"1": "(epic)"}, "mode": "whitelist"}
    assert judge(epic, reply(), dict(reply(), machine_settings=got_epic), started) == []
    for wrong in ("(normal)", "(> epic)"):
        got_wrong = dict(got_epic, filters={"1": wrong})
        assert judge(epic, reply(), dict(reply(), machine_settings=got_wrong), started) != [], wrong
    ask = {"expect": {"machine": [0, 0], "machine_requests": {"on": True, "requests": [
        {"slots": [[3, "iron-plate (≥ uncommon)", 0, None]]}]}}}
    got_ask = {"on": True, "trash_unrequested": False, "requests": [{"group": "", "active": True, "multiplier": 1.0,
        "slots": [{"slot": 3, "item": "iron-plate (≥ uncommon)", "min": 0}]}]}
    assert judge(ask, reply(), dict(reply(), machine_requests=got_ask), started) == []
    raised = {"on": True, "trash_unrequested": False, "requests": [{"group": "", "active": True, "multiplier": 1.0,
        "slots": [{"slot": 3, "item": "iron-plate (≥ uncommon)", "min": 0, "max": 5}]}]}
    assert judge(ask, reply(), dict(reply(), machine_requests=raised), started) != [], "a maximum is compared"
    assert judge(ask, reply(), dict(reply(), machine_requests=dict(got_ask, requests=[dict(
        got_ask["requests"][0], slots=[{"slot": 3, "item": "iron-plate (≥ uncommon)", "min": 3}])])), started) != []
    assert judge(ask, reply(), dict(reply(), machine_requests=dict(got_ask, requests=[dict(
        got_ask["requests"][0], slots=[{"slot": 3, "item": "iron-plate (uncommon)", "min": 0}])])), started) != [], \
        "a comparator is part of the name"
    print("self-test passed")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        main()
