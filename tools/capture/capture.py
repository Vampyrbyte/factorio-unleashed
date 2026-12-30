#!/usr/bin/env python3
"""Compare the client's rendering of a view with the game's own screenshot of it (PLAN.md, "Fidelity").

    tools/capture/capture.py [--save SAVE] [--at X,Y] [--zoom Z] [--size WxH] [--name NAME] [--out DIR]
                             [--scene transitions] [--daytime D] [--game-only] [--seed N]
    tools/capture/capture.py --game-only --scene inserter_stress --census R [--census-wait S] [--save-as NAME]

Runs a separate Factorio instance (its own config and write directory under
~/.cache/factorio-unleashed/capture, so the normal install's settings, mods and saves aren't touched)
with the bridge and the unleashed-capture mod, windowed on OUTPUT (default DP-2), on a copy of SAVE.
Then:
  1. the client loads the view offscreen and says when it is ready (`unleashed --offscreen --sync`);
  2. both pictures are taken at the same tick: the client draws the view then, ours.png, and the capture mod
     takes the game's screenshot of the same view, game.png;
  3. diff.py compares them: diff.png (heatmap), compare.png (side by side), and a score.

Without --save, a fixed-seed freeplay map is made once and reused (no intro dialog, no crash site).
--scene paints a test scene around --at first (in the run's copy of the save): `transitions` is shapes
of concrete, refined concrete, stone path, grass, hazard concrete and water on sand, covering every
transition piece (view it with --size 1536x1152 at zoom 1); `water` is a plain 48 x 48 pond; `entities` a
grid of common entities; `wires` pairs of poles joined by copper wire at several lengths and angles;
`lamps` lit lamps on an endless power source, with a few machines; `machines` working and idle machines,
kept working by the capture mod, and a steam engine on its own network. `logistics` belts carrying items,
fed and emptied by inserters, with a splitter, an underground pair, a side-load and a turn. `movers` biters walking to and fro, a car
driving a circle and a character walking a square, kept moving by the capture mod.
--daytime sets the time of day (0 noon, 0.5 midnight; default noon): the capture mod sets and freezes it on the
surface (so lamps light as they would then), the screenshot is taken at it, and the client draws it. The surface
is frozen at that time of day. A long session would otherwise run into dusk. Both pictures are of the same tick:
the client says when its view has settled, and the game's screenshot is taken SHOT_LEAD ticks later.
--window-grab also saves window.png: a grab of the game's own window, with the GUI hidden, for overlays
(such as pole supply areas) that the game's screenshot leaves out.
harness.py runs a list of views (cases.json) the same way, in one session.
Factorio is started on X11 (XWayland), where its display index is honoured; the display it lands on is
checked against its own display list and it's restarted on the right one if needed. With --nested it
runs hidden in a headless gamescope instead (its own X display), and --window-grab points the game's
pointer at --cursor.
"""
import argparse
import contextlib
import itertools
import json
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

REPO = Path(__file__).resolve().parents[2]
TOOLS = Path(__file__).resolve().parent
CACHE = Path(os.environ.get("XDG_CACHE_HOME", Path.home() / ".cache")) / "factorio-unleashed"
INSTANCE = CACHE / "capture"
SPACE_AGE_INSTANCE = CACHE / "capture-sa"  # with --space-age: its own config, mods and saves
SPACE_AGE_MODS = ["elevated-rails", "quality", "recycler", "space-age"]

# Request ids for the capture mod: each request is resent until answered, so ids must not repeat in a
# session or a late answer to one could be taken for the next.
REQUEST_IDS = itertools.count(1)

DISPLAY_LINE = re.compile(r"^\s*[\d.]+\s+\[(\d+)\]: (\S+)")
SCREEN_LINE = re.compile(r"\[Screen: (\d+)\]")
X11_WINDOW = re.compile(r'^\s*(0x[0-9a-fA-F]+) "([^"]*)"')
NET_WM_PID = re.compile(r"_NET_WM_PID\(CARDINAL\) = (\d+)")
NESTED_SIZE = (1920, 1080)  # the hidden game's window, in pixels
XWAYLAND_DISPLAY = re.compile(r"Starting Xwayland on (:\d+)")
SHOT_LEAD = 60  # ticks after the client is ready that both pictures are taken


def log(msg):
    print(f"[capture] {msg}", flush=True)


def add_session_args(ap, client_default=REPO / "client" / "target" / "debug" / "unleashed"):
    """The options for running the capture instance, shared with harness.py."""
    ap.add_argument("--save", type=Path, help="save to capture from (default: a fixed-seed freeplay map)")
    ap.add_argument("--factorio", type=Path, default=Path.home() / "factorio")
    ap.add_argument("--bridge-mod", type=Path, help="the unleashed-bridge mod folder (default: from FACTORIO/mods)")
    ap.add_argument("--client", type=Path, default=client_default)
    ap.add_argument("--output", default="DP-2", help="display for the Factorio window (default DP-2; look.py: DP-1)")
    ap.add_argument("--port", type=int, default=34400, help="the instance's Lua UDP port (default 34400)")
    ap.add_argument("--timeout", type=float, default=90, help="seconds to wait for each step (default 90)")
    ap.add_argument("--keep-open", action="store_true", help="leave Factorio running afterwards")
    ap.add_argument("--seed", type=int, default=20261127, help="map seed of the default map (default 20261127)")
    ap.add_argument("--nested", action="store_true",
                    help="run Factorio hidden in a headless gamescope (1920x1080, nothing on the desktop) instead of "
                         "on --output; --window-grab then also moves the game's pointer to --cursor. Needs gamescope, "
                         "xwininfo and xprop")
    ap.add_argument("--space-age", action="store_true",
                    help="run the instance with Space Age: its own folder (capture-sa), and the mods elevated-rails, "
                         "quality, recycler and space-age enabled")


def instance_dir(args):
    """The capture instance's folder: capture-sa with --space-age, else capture."""
    return SPACE_AGE_INSTANCE if getattr(args, "space_age", False) else INSTANCE


def parse_place(spec):
    """One --place value, NAME,DX,DY[,DIR], as a setup `place` entry {"name", "dx", "dy", "dir"} (ints; DIR
    defaults to 0, north, in 16-way directions). Raises argparse.ArgumentTypeError when it doesn't parse."""
    error = argparse.ArgumentTypeError(f"--place wants NAME,DX,DY[,DIR], got {spec!r}")
    parts = spec.split(",")
    if len(parts) not in (3, 4):
        raise error
    name = parts[0].strip()
    if not name:
        raise error
    try:
        dx, dy = int(parts[1]), int(parts[2])
        direction = int(parts[3]) if len(parts) == 4 else 0
    except ValueError:
        raise error from None
    if direction not in (0, 4, 8, 12):
        raise error
    return {"name": name, "dx": dx, "dy": dy, "dir": direction}


def parse_args():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    add_session_args(ap)
    ap.add_argument("--at", default="0,0", help="view centre in tiles, X,Y (default 0,0)")
    ap.add_argument("--zoom", type=float, default=1.0)
    ap.add_argument("--size", default="1024x1024", help="image size WxH (default 1024x1024)")
    ap.add_argument("--name", default="view", help="capture name (output folder name)")
    ap.add_argument("--out", type=Path, help="output folder (default ~/.cache/factorio-unleashed/captures/NAME)")
    ap.add_argument("--game-only", action="store_true", help="only the game's screenshot: no client, no diff")
    ap.add_argument("--burst", type=int, metavar="N",
                    help="with --game-only: N game screenshots, one every --every ticks (frame-N.png and ticks.txt in the output)")
    ap.add_argument("--background", action="store_true",
                    help="with --burst and --scene machines: afterwards remove the machines, wait for their smoke to clear and "
                         "take the same view again (background.png), to measure the smoke against")
    ap.add_argument("--census", type=int, metavar="R", default=None,
                    help="with --game-only and --scene: count the busy inserters within R tiles of --at (5 counts, 2 s "
                         "apart) into census.json in the output folder")
    ap.add_argument("--census-wait", type=float, default=None,
                    help="with --census: seconds to wait before the first count (default 30)")
    ap.add_argument("--save-as", metavar="NAME", default=None,
                    help="with --game-only: save the game as _autosave-NAME.zip in the instance's saves, once the "
                         "screenshot is taken")
    ap.add_argument("--every", type=int, help="ticks between --burst screenshots (default 1)")
    ap.add_argument("--scene", choices=["transitions", "water", "entities", "wires", "lamps", "machines", "logistics", "movers", "splitters", "ghosts", "ghosts-bare", "pipe-ends", "pipe-joins", "joined-shapes", "open-gates", "cliffs", "preview", "inserter_stress"],
                    help="paint a test scene around --at first (the capture mod's; on the run's copy of the save)")
    ap.add_argument("--scene-at", help="where to paint the scene, X,Y (default: --at)")
    ap.add_argument("--place", action="append", type=parse_place, default=[], metavar="NAME,DX,DY[,DIR]",
                    help="place an entity DX,DY tiles from --at (DIR 0/4/8/12: N/E/S/W), after any "
                         "--setup-case and --scene; repeatable")
    ap.add_argument("--fast-replace-table", action="store_true",
                    help="write the game's fast-replace table (belts, undergrounds, splitters held over each other, every facing) "
                         "to fast_replace.json in the output folder, and take no screenshots")
    ap.add_argument("--setup-case", metavar="NAME",
                    help="build look.py case NAME's playground (its `setup`, from tools/capture/cases.json) at its `at` "
                         "first; sets --at and --zoom from the case")
    ap.add_argument("--water-tick", type=int, default=0, help="the game screenshot's water animation tick (default 0)")
    ap.add_argument("--daytime", type=float,
                    help="time of day, 0 noon to 0.5 midnight (default: noon)")
    ap.add_argument("--hand", metavar="ITEM",
                    help="capture with ITEM in the player's cursor and its building preview shown (both sides)")
    ap.add_argument("--cursor", metavar="X,Y",
                    help="with --hand: the client's preview tile (default: --at)")
    ap.add_argument("--window-grab", action="store_true",
                    help="also grab the game's own window into window.png: the player's view at --at/--zoom with the GUI "
                         "hidden and --hand held, so cursor overlays such as pole supply areas show (the player's "
                         "character stands at the centre). Needs xwininfo, xprop and ImageMagick's import (X11/XWayland)")
    args = ap.parse_args()
    args.setup_spec = None
    if args.setup_case:
        # The case's spot and zoom win over --at and --zoom: the playground is built where the case is.
        spec = json.loads((TOOLS / "cases.json").read_text())
        cases = {c["name"]: c for c in spec["cases"]}
        case = cases.get(args.setup_case)
        if case is None:
            sys.exit(f"unknown case {args.setup_case!r}; the cases are {sorted(cases)}")
        args.at = case["at"]
        args.zoom = float(case.get("zoom", 1))
        args.setup_spec = case.get("setup")
    if args.window_grab and args.burst is not None:
        ap.error("--window-grab doesn't go with --burst")
    if args.burst is not None:
        if not args.game_only:
            ap.error("--burst needs --game-only")
        if args.burst < 1:
            ap.error("--burst must be at least 1")
    if args.background and (args.burst is None or args.scene != "machines"):
        ap.error("--background needs --burst and --scene machines")
    if args.every is not None and args.burst is None:
        ap.error("--every needs --burst")
    if args.every is None:
        args.every = 1
    if (args.census is not None or args.census_wait is not None or args.save_as) and not args.game_only:
        ap.error("--census, --census-wait and --save-as need --game-only")
    if args.census_wait is not None and args.census is None:
        ap.error("--census-wait needs --census")
    if args.census is not None and not args.scene:
        ap.error("--census needs --scene")
    if args.census is not None and args.census < 1:
        ap.error("--census R must be at least 1")
    if (args.census is not None or args.save_as) and args.fast_replace_table:
        ap.error("--census and --save-as don't go with --fast-replace-table")
    if args.save_as and args.burst is not None:
        ap.error("--save-as doesn't go with --burst")
    if args.save_as and not re.fullmatch(r"[A-Za-z0-9_-]+", args.save_as):
        ap.error("--save-as: letters, digits, - and _ only")
    return args


def mods_dir(args):
    mods = instance_dir(args) / "write" / "mods"
    mods.mkdir(parents=True, exist_ok=True)
    bridge = (args.bridge_mod or (args.factorio / "mods" / "unleashed-bridge")).resolve()
    if not (bridge / "info.json").exists():
        sys.exit(f"no bridge mod at {bridge} (use --bridge-mod)")
    for name, target in [("unleashed-bridge", bridge), ("unleashed-capture", TOOLS / "unleashed-capture")]:
        link = mods / name
        if link.is_symlink() or link.exists():
            link.unlink()
        link.symlink_to(target)
    space = getattr(args, "space_age", False)
    mod_list = [{"name": "base", "enabled": True}] + [{"name": m, "enabled": space} for m in SPACE_AGE_MODS]
    mod_list += [{"name": "unleashed-bridge", "enabled": True}, {"name": "unleashed-capture", "enabled": True}]
    (mods / "mod-list.json").write_text(json.dumps({"mods": mod_list}, indent=1))


def write_config(args, display_index):
    cfg = instance_dir(args) / "config" / "config.ini"
    cfg.parent.mkdir(parents=True, exist_ok=True)
    cfg.write_text(
        # English names: the cases type English item and recipe names into the search.
        "[general]\n"
        "locale=en\n"
        "[path]\n"
        f"read-data={args.factorio / 'data'}\n"
        f"write-data={instance_dir(args) / 'write'}\n"
        "[graphics]\n"
        f"preferred-display-index={display_index}\n"
        "full-screen=false\n"
        # Screenshots already hide clouds; off in the live window too, so window grabs match.
        "show-clouds=false\n"
    )
    return cfg


def factorio_bin(args):
    return args.factorio / "bin" / "x64" / "factorio"


def default_save(args):
    save = instance_dir(args) / "saves" / ("capture-default.zip" if args.seed == 20261127 else f"capture-seed-{args.seed}.zip")
    if save.exists():
        return save
    save.parent.mkdir(parents=True, exist_ok=True)
    cfg = write_config(args, 0)
    log(f"making the default map: {save}")
    r = subprocess.run(
        [factorio_bin(args), "-c", cfg, "--create", save, "--map-gen-seed", str(args.seed)],
        capture_output=True, text=True, timeout=args.timeout,
    )
    if r.returncode != 0 or not save.exists():
        sys.exit("couldn't make the default map:\n" + r.stdout[-2000:] + r.stderr[-2000:])
    return save


def xwayland_display(log: str) -> str | None:
    """The X display gamescope's Xwayland started on (":N"), from its log; None if the log doesn't say yet."""
    m = XWAYLAND_DISPLAY.search(log)
    return m.group(1) if m else None


def x_env(display: str | None) -> dict | None:
    """The environment for an X tool on `display`; None (the normal environment) when there's none."""
    return dict(os.environ, DISPLAY=display) if display else None


def pointer_pixel(at: str, cursor: str, zoom: float) -> tuple[int, int]:
    """The window pixel of tile `cursor` when the view is centred on tile `at` (both "X,Y")."""
    ax, ay = (float(v) for v in at.split(","))
    cx, cy = (float(v) for v in cursor.split(","))
    return (round(NESTED_SIZE[0] / 2 + (cx - ax) * 32 * zoom), round(NESTED_SIZE[1] / 2 + (cy - ay) * 32 * zoom))


def view_centre(reply: dict, at: str) -> str:
    """Where the game window is centred: the player's position from a goto reply ("X,Y"), else `at`."""
    if "x" in reply and "y" in reply:
        return f"{reply['x']},{reply['y']}"
    return at


def move_player(args) -> dict:
    """Teleports the game's player to --at (the mod's goto), so our client's character and build reach are
    where the game's are; exits on an error. The reply (goto_done, with the player's x, y)."""
    x, y = (float(v) for v in args.at.split(","))
    reply = request(args, {"t": "goto", "x": x, "y": y, "zoom": args.zoom}, ("goto_done", "shot_error"))
    if reply["t"] == "shot_error":
        sys.exit(f"the view failed: {reply.get('error')}")
    return reply


def gone(pid: int, wait: float) -> bool:
    """Whether process pid has exited (or is a zombie) within wait seconds."""
    deadline = time.time() + wait
    while True:
        try:
            os.kill(pid, 0)
            state = Path(f"/proc/{pid}/stat").read_text().rsplit(")", 1)[1].split()[0]
        except (ProcessLookupError, FileNotFoundError):
            return True
        if state == "Z":
            return True
        if time.time() >= deadline:
            return False
        time.sleep(0.2)


class Factorio:
    def __init__(self, args, save):
        self.args = args
        self.save = save
        self.proc = None
        self.display = None  # the hidden game's X display, with --nested
        self.factorio_pid = None  # the hidden game's own process id, with --nested
        self.log_path = instance_dir(args) / "factorio.out"

    def start(self, display_index):
        cfg = write_config(self.args, display_index)
        run_save = instance_dir(self.args) / "run" / "save.zip"
        run_save.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(self.save, run_save)
        env = dict(os.environ, SDL_VIDEO_DRIVER="x11")
        cmd = [factorio_bin(self.args), "-c", cfg, "--load-game", run_save, "--enable-lua-udp", str(self.args.port)]
        nested = self.args.nested
        if nested:
            w, h = str(NESTED_SIZE[0]), str(NESTED_SIZE[1])
            cmd = ["gamescope", "--backend", "headless", "-W", w, "-H", h, "-w", w, "-h", h, "--", *cmd]
        self.log_file = open(self.log_path, "w")
        # With --nested, gamescope, its Xwayland and Factorio share one process group, so stop() can signal all.
        self.proc = subprocess.Popen(cmd, stdout=self.log_file, stderr=subprocess.STDOUT, env=env,
                                     start_new_session=nested)
        if not nested:
            return
        deadline = time.time() + self.args.timeout
        while time.time() < deadline:
            if self.proc.poll() is not None:
                sys.exit("gamescope exited:\n" + self.text()[-3000:])
            self.display = xwayland_display(self.text())
            if self.display:
                return
            time.sleep(0.2)
        self.stop()
        sys.exit("gamescope made no X display")

    def text(self):
        try:
            return self.log_path.read_text(errors="replace")
        except FileNotFoundError:
            return ""

    def wait_for(self, pattern, what):
        deadline = time.time() + self.args.timeout
        while time.time() < deadline:
            if self.proc.poll() is not None:
                sys.exit(f"Factorio exited while waiting for {what}:\n" + self.text()[-3000:])
            m = re.search(pattern, self.text(), re.M)
            if m:
                return m
            time.sleep(0.2)
        self.stop()
        sys.exit(f"timed out waiting for {what}")

    def displays(self):
        """{index: name} from Factorio's own display list, and the index it opened on."""
        text = self.text()
        found = {int(m.group(1)): m.group(2) for m in map(DISPLAY_LINE.match, text.splitlines()) if m}
        screen = SCREEN_LINE.search(text)
        return found, int(screen.group(1)) if screen else None

    def stop(self):
        if self.args.nested and self.proc:
            # Factorio first, alone, while its X display is still up: a signal to the whole group takes Xwayland
            # away under it and signals it twice, and it crashes on the way out (a core dump each time).
            if self.factorio_pid and self.proc.poll() is None:
                with contextlib.suppress(ProcessLookupError):
                    os.kill(self.factorio_pid, signal.SIGINT)
                if not gone(self.factorio_pid, 15):
                    with contextlib.suppress(ProcessLookupError):
                        os.kill(self.factorio_pid, signal.SIGKILL)
            # The whole group (gamescope, its Xwayland, Factorio), even once gamescope itself has exited.
            if self.proc.poll() is None:
                with contextlib.suppress(ProcessLookupError):
                    os.killpg(self.proc.pid, signal.SIGTERM)
                with contextlib.suppress(subprocess.TimeoutExpired):
                    self.proc.wait(15)
            deadline = time.time() + 5
            while time.time() < deadline:  # give the rest of the group a moment to exit on its own
                try:
                    os.killpg(self.proc.pid, 0)
                except ProcessLookupError:
                    break
                time.sleep(0.2)
            with contextlib.suppress(ProcessLookupError):
                os.killpg(self.proc.pid, signal.SIGKILL)
            if self.proc.poll() is None:
                self.proc.wait()
        elif self.proc and self.proc.poll() is None:
            self.proc.send_signal(signal.SIGINT)
            try:
                self.proc.wait(15)
            except subprocess.TimeoutExpired:
                self.proc.kill()
                self.proc.wait()


def launch(args, save):
    """Starts Factorio on args.output; returns it once its Lua UDP port is listening."""
    if args.nested:
        missing = [t for t in ("gamescope", "xwininfo", "xprop") if not shutil.which(t)]
        if missing:
            sys.exit("--nested needs gamescope, xwininfo and xprop; missing: " + ", ".join(missing))
        game = Factorio(args, save)
        try:
            game.start(1)
            game.wait_for(r"Lua UDP socket listening on port", "the Lua UDP port")
            game.factorio_pid = xprop_pid(find_window(None, game.display), game.display)
            if game.factorio_pid is None:
                sys.exit("couldn't read the hidden Factorio window's pid")
        except BaseException:
            game.stop()
            raise
        log(f"Factorio is up hidden in gamescope on {game.display} (pid {game.factorio_pid}, process group {game.proc.pid}; stop it with kill -INT {game.factorio_pid}, then kill -TERM -- -{game.proc.pid}), Lua UDP port {args.port}")
        return game
    game = Factorio(args, save)
    index_file = instance_dir(args) / "display-index"
    index = int(index_file.read_text()) if index_file.exists() else 1
    for _ in range(2):
        game.start(index)
        game.wait_for(r"Available displays: \d+", "the display list")
        game.wait_for(r"Video driver", "the video driver")
        time.sleep(0.5)  # the display lines follow
        found, screen = game.displays()
        wanted = next((i for i, name in found.items() if name == args.output), None)
        if wanted is None:
            game.stop()
            sys.exit(f"no display named {args.output} in Factorio's list: {found}")
        if screen == wanted:
            index_file.write_text(str(wanted))
            game.wait_for(r"Lua UDP socket listening on port", "the Lua UDP port")
            log(f"Factorio is up on {args.output} (display {wanted}), Lua UDP port {args.port}")
            return game
        log(f"Factorio opened on display {screen}, not {args.output} ({wanted}); restarting there")
        game.stop()
        index = wanted
    sys.exit(f"couldn't get Factorio onto {args.output}")


@contextlib.contextmanager
def session(args):
    """Factorio up on the capture instance for the duration (stopped afterwards unless --keep-open)."""
    if not args.client.exists():
        sys.exit(f"no client at {args.client} (cargo build in client/)")
    mods_dir(args)
    save = args.save.resolve() if args.save else default_save(args)
    game = launch(args, save)
    args.factorio_pid = game.factorio_pid or game.proc.pid  # for tools that place its window (look.py)
    args.x_display = game.display  # None unless --nested
    try:
        yield save
    finally:
        if not args.keep_open:
            game.stop()


def client_command(args, out_png, at, zoom, size, daytime=None, hand=None, cursor=None):
    """The command line of the client's offscreen render of a view, into out_png."""
    cmd = [
        args.client, "--offscreen", out_png, "--at", at, "--zoom", str(zoom), "--size", size,
        "--bridge", str(args.port), "--factorio", args.factorio, "--timeout", str(args.timeout),
    ]
    if daytime is not None:
        cmd += ["--daytime", str(daytime)]
    if hand is not None:
        cmd += ["--hand", hand, "--cursor", cursor or at]
    return cmd


def parse_ready(line):
    """The tick N of a `ready N` line from the client, or None for any other line."""
    m = re.fullmatch(r"ready (\d+)", line.strip())
    return int(m[1]) if m else None


def client_failure(log_path, code):
    """The message for a failed client: its exit code (or the signal that killed it), then the end of its log."""
    if code < 0:
        why = "; possibly by this tool, after its --timeout + 30 s" if -code == signal.SIGKILL else ""
        head = f"the client was killed (signal {-code}{why}):\n"
    else:
        head = f"the client failed (exit code {code}):\n"
    return head + log_path.read_text()[-3000:]


def capture_pair(args, out, name, at, zoom, size, water_tick=0, daytime=None, hand=None, cursor=None):
    """The client's render and the game's screenshot of a view, of the same tick: out/ours.png, out/game.png
    and out/client.log. Returns the game's tick.

    The client prints `ready N` once its view has settled, then reads the tick to draw from stdin. The game's
    screenshot is taken SHOT_LEAD ticks after N. A game shot at tick S goes with the client's frame at tick S + 1:
    a shot taken in on_tick shows the world before that tick's update, and so does the bridge's tick before it.
    The client is told its tick before the game gets there.
    """
    cmd = client_command(args, out / "ours.png", at, zoom, size, daytime, hand, cursor) + ["--sync"]
    log("client: " + " ".join(map(str, cmd)))
    log_path = out / "client.log"
    with open(log_path, "w") as err:
        proc = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=err, text=True)
        guard = threading.Timer(args.timeout + 30, proc.kill)  # a hang must not block the run for ever
        guard.start()
        try:
            ready = None
            for line in proc.stdout:
                ready = parse_ready(line)
                if ready is not None:
                    break
            if ready is None:
                sys.exit(client_failure(log_path, proc.wait()))
            shot_tick = ready + SHOT_LEAD
            try:
                proc.stdin.write(f"{shot_tick + 1}\n")
                proc.stdin.close()
            except BrokenPipeError:  # the client has gone before it read its tick: say why, as when stdout ends
                sys.exit(client_failure(log_path, proc.wait()))
            shot, tick = take_screenshot(args, name, at, zoom, size, water_tick, daytime or 0, hand, at_tick=shot_tick)
            shutil.copyfile(shot, out / "game.png")
            code = proc.wait()
        finally:
            guard.cancel()
            if proc.poll() is None:
                proc.kill()
            proc.wait()
    if code != 0:
        sys.exit(client_failure(log_path, code))
    wrote = [l for l in log_path.read_text().splitlines() if "wrote" in l]
    if wrote:
        log("client " + wrote[-1].split("] ", 1)[-1])
    return tick


def request(args, msg, answers):
    """Sends `msg` to the capture mod until it answers with one of `answers` (same id, given here)."""
    msg = dict(msg, id=next(REQUEST_IDS))
    sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    sock.bind(("127.0.0.1", 0))
    sock.settimeout(1.0)
    deadline = time.time() + args.timeout
    while time.time() < deadline:
        sock.sendto(json.dumps(msg).encode(), ("127.0.0.1", args.port))
        try:
            while True:
                data, _ = sock.recvfrom(65536)
                reply = json.loads(data.decode("utf-8", "replace"))
                if reply.get("id") == msg["id"] and reply.get("t") in answers:
                    return reply
        except (socket.timeout, ValueError):
            pass
    sys.exit("the capture mod didn't answer (is the game paused?)")


def paint_scene(args, scene, at):
    """Paints a scene at `at` ("X,Y"); returns the mod's reply, whose `placed` is None for scenes that don't send it."""
    x, y = (float(v) for v in at.split(","))
    reply = request(args, {"t": "scene", "name": scene, "x": x, "y": y}, ("scene_done", "scene_error"))
    if reply["t"] == "scene_error":
        sys.exit(f"the scene failed: {reply.get('error')}")
    placed = reply.get("placed")
    log(f"painted scene {scene} at {at}" + (f" (placed {placed})" if placed is not None else "")
        + (f" (failed: {reply['failed']})" if reply.get("failed") else ""))
    for e in reply.get("ends") or []:  # what the game says each thing is joined to
        said = {k: v for k, v in e.items() if k not in ("name", "ghost", "x", "y")}
        log(f"  {e['name']}{' (ghost)' if e.get('ghost') else ''} at {e['x']},{e['y']}: {json.dumps(said)}")
    return reply


def set_daytime(args, daytime):
    reply = request(args, {"t": "daytime", "daytime": daytime}, ("daytime_set", "shot_error"))
    if reply["t"] != "daytime_set":
        sys.exit(f"setting the time of day failed: {reply.get('error')}")
    log(f"time of day set to {daytime} (frozen)")
    time.sleep(1)  # lamps switch over the next ticks


def take_screenshot(args, name, at, zoom, size, water_tick=0, daytime=0, hand=None, at_tick=None):
    """The game's screenshot of a view; returns its path (in the instance's script-output) and tick.

    With at_tick, the screenshot is taken at that tick (the mod waits for it)."""
    x, y = (float(v) for v in at.split(","))
    w, h = (int(v) for v in size.split("x"))
    rel = f"capture/{name}.png"
    target = instance_dir(args) / "write" / "script-output" / rel
    if target.exists():
        target.unlink()
    msg = {"t": "shot", "x": x, "y": y, "zoom": zoom, "w": w, "h": h, "path": rel,
           "daytime": daytime, "water_tick": water_tick}
    if hand is not None:
        msg["hand"] = hand
    if at_tick is not None:
        msg["at"] = at_tick
    reply = request(args, msg, ("shot_queued", "shot_error"))
    if reply["t"] == "shot_error":
        sys.exit(f"the screenshot failed: {reply.get('error')}")
    log(f"game screenshot queued at tick {reply.get('tick')}")
    deadline = time.time() + args.timeout
    # Written by the game's screenshot threads: wait for a complete PNG.
    last = -1
    while time.time() < deadline:
        if target.exists():
            data = target.read_bytes()
            if data.endswith(b"IEND\xaeB`\x82") and len(data) == last:
                return target, reply.get("tick")
            last = len(data)
        time.sleep(0.25)
    sys.exit(f"the screenshot never appeared at {target}")


def take_burst(args, out):
    """N game screenshots of a view, --every ticks apart, into out/frame-K.png; the ticks go in out/ticks.txt."""
    x, y = (float(v) for v in args.at.split(","))
    w, h = (int(v) for v in args.size.split("x"))
    folder = instance_dir(args) / "write" / "script-output" / "capture" / args.name
    shutil.rmtree(folder, ignore_errors=True)
    rel = f"capture/{args.name}/frame-%d.png"
    reply = request(args, {"t": "burst", "x": x, "y": y, "zoom": args.zoom, "w": w, "h": h, "path": rel,
                           "count": args.burst, "every": args.every, "daytime": args.daytime or 0},
                    ("burst_queued", "shot_error"))
    if reply["t"] == "shot_error":
        sys.exit(f"the burst failed: {reply.get('error')}")
    deadline = time.time() + args.timeout + args.burst * 5
    while time.time() < deadline:
        last = folder / f"frame-{args.burst - 1}.png"
        if (folder / "ticks.txt").exists() and last.exists():
            data = last.read_bytes()
            if data.endswith(b"IEND\xaeB`\x82"):
                break
        time.sleep(0.5)
    else:
        sys.exit("the burst never finished")
    time.sleep(1)
    for f in folder.iterdir():
        shutil.copyfile(f, out / f.name)
    log(f"{args.burst} frames in {out}")


def factorio_windows(tree: str) -> list[tuple[str, str]]:
    """(id, title) of each Factorio window in `xwininfo -root -tree` output, in order."""
    found = []
    for line in tree.splitlines():
        m = X11_WINDOW.match(line)
        if m and m.group(2).startswith("Factorio"):
            found.append((m.group(1), m.group(2)))
    return found


def window_pid(xprop: str) -> int | None:
    """The process id in `xprop _NET_WM_PID` output, or None."""
    m = NET_WM_PID.search(xprop)
    return int(m.group(1)) if m else None


def png_size(data: bytes) -> tuple[int, int]:
    """Width and height of a PNG, from its IHDR chunk."""
    return int.from_bytes(data[16:20], "big"), int.from_bytes(data[20:24], "big")


def find_mark(path: Path) -> tuple[int, int] | None:
    """The centre pixel of the magenta mark in a grab (r >= 230, g <= 40, b >= 230), or None when fewer
    than 50 pixels match."""
    import numpy as np  # only window grabs need these
    from PIL import Image

    rgb = np.asarray(Image.open(path).convert("RGB")).astype(int)
    ys, xs = np.nonzero((rgb[..., 0] >= 230) & (rgb[..., 1] <= 40) & (rgb[..., 2] >= 230))
    if len(xs) < 50:
        return None
    return round(float(xs.mean())), round(float(ys.mean()))


def grab_into(wid: str, display: str | None, target: Path):
    """`import -window` of window `wid` into `target` (exits on failure)."""
    if target.exists():
        target.unlink()
    r = subprocess.run(["import", "-window", wid, str(target)], capture_output=True, text=True, timeout=30,
                       env=x_env(display))
    if r.returncode != 0 or not target.exists():
        sys.exit("import failed: " + r.stderr[-2000:])


def xprop_pid(wid: str, display: str | None = None) -> int | None:
    """The process id of window `wid` (its _NET_WM_PID), or None."""
    xprop = subprocess.run(["xprop", "-id", wid, "_NET_WM_PID"], capture_output=True, text=True, timeout=10,
                           env=x_env(display)).stdout
    return window_pid(xprop)


def find_window(pid: int | None, display: str | None = None) -> str:
    """The id of the Factorio window that belongs to process `pid` (the first one if None), on `display`."""
    tree = subprocess.run(["xwininfo", "-root", "-tree"], capture_output=True, text=True, timeout=10,
                          env=x_env(display)).stdout
    found = factorio_windows(tree)
    for wid, _ in found:
        if pid is None or xprop_pid(wid, display) == pid:
            return wid
    sys.exit(f"no Factorio window of pid {pid} (Factorio windows: {found})")


def grab_window(args, out: Path) -> dict:
    """The game's own window, showing the view with the GUI hidden, into out/window.png."""
    tools = ["xwininfo", "xprop", "import"] + (["xte"] if args.nested else [])
    missing = [t for t in tools if not shutil.which(t)]
    if missing:
        sys.exit("--window-grab needs " + ", ".join(tools) + "; missing: " + ", ".join(missing))
    reply = move_player(args)
    centre = view_centre(reply, args.at)
    cx, cy = (float(v) for v in centre.split(","))
    ax, ay = (float(v) for v in args.at.split(","))
    if abs(cx - ax) > 0.01 or abs(cy - ay) > 0.01:
        log(f"the player stands at {centre}, not {args.at}: the window is centred there")
    reply = request(args, {"t": "gui", "show": False}, ("gui_done", "shot_error"))
    if reply["t"] == "shot_error":
        sys.exit(f"hiding the GUI failed: {reply.get('error')}")
    if reply.get("missing"):
        log("couldn't hide: " + ", ".join(reply["missing"]))
    wid = find_window(args.factorio_pid, args.x_display)
    if args.hand:
        reply = request(args, {"t": "hold", "hand": args.hand}, ("hold_done", "shot_error"))
        if reply["t"] == "shot_error":
            sys.exit(f"holding {args.hand} failed: {reply.get('error')}")
    pointer_computed = None
    if args.nested:
        # The game's cursor tile is found on screen: a magenta mark is drawn on it, a calibration grab
        # finds the mark, and the pointer goes to its centre. The computed pixel is the fallback.
        cursor = args.cursor or args.at
        mx, my = (float(v) for v in cursor.split(","))
        reply = request(args, {"t": "mark", "x": mx, "y": my}, ("mark_done", "shot_error"))
        if reply["t"] == "shot_error":
            sys.exit(f"marking the cursor tile failed: {reply.get('error')}")
        time.sleep(1.0)
        grab_into(wid, args.x_display, out / "calibrate.png")
        request(args, {"t": "mark"}, ("mark_done", "shot_error"))  # reply not checked
        computed = pointer_pixel(centre, cursor, args.zoom)
        found = find_mark(out / "calibrate.png")
        if found is None:
            log("no mark found in calibrate.png; the pointer goes to the computed pixel")
            px, py = computed
        else:
            px, py = found
            log(f"pointer at the mark {px},{py} (computed {computed[0]},{computed[1]})")
        # The first move makes sure the pointer moves, the second lands it on the cursor tile.
        for x in (px + 1, px):
            r = subprocess.run(["xte", f"mousemove {x} {py}"], env=x_env(args.x_display), capture_output=True,
                               text=True, timeout=10)
            if r.returncode != 0:
                log(f"xte failed ({r.returncode}): {r.stderr.strip()}")
        pointer = [px, py]
        pointer_computed = list(computed)
    else:
        pointer = None
        log("no --nested: the pointer isn't moved, so the game may draw no cursor overlays")
    time.sleep(1.5)  # the game redraws
    target = out / "window.png"
    grab_into(wid, args.x_display, target)
    # Put the GUI and the cursor back for the rest of the session (replies not checked).
    request(args, {"t": "gui", "show": True}, ("gui_done", "shot_error"))
    if args.hand:
        request(args, {"t": "hold"}, ("hold_done", "shot_error"))
    size = png_size(target.read_bytes())
    log(f"window grab {wid} {size[0]}x{size[1]} in {target}")
    view = [float(v) for v in centre.split(",")]
    return {"path": "window.png", "window": wid, "size": list(size), "pointer": pointer,
            "pointer_computed": pointer_computed, "view_centre": view}


def take_census(args, out):
    """Five busy-inserter counts within --census tiles of the scene, 2 s apart, after --census-wait seconds.
    Writes them to out/census.json and returns them as {"total", "busy"} dicts."""
    time.sleep(args.census_wait if args.census_wait is not None else 30.0)
    x, y = (float(v) for v in (args.scene_at or args.at).split(","))
    census = []
    for i in range(5):
        if i:
            time.sleep(2)
        reply = request(args, {"t": "census", "x": x, "y": y, "r": args.census}, ("census", "shot_error"))
        if reply["t"] == "shot_error":
            sys.exit(f"census failed: {reply.get('error')}")
        census.append({"total": reply["total"], "busy": reply["busy"]})
        log(f"census: busy {reply['busy']} of {reply['total']}")
    (out / "census.json").write_text(json.dumps(census, indent=1))
    return census


def save_game(args):
    """Saves the game as _autosave-NAME.zip (NAME = --save-as) and waits until the file has stopped growing."""
    path = instance_dir(args) / "write" / "saves" / f"_autosave-{args.save_as}.zip"
    if path.exists():
        path.unlink()  # so the file we wait for is this save, not an old one
    reply = request(args, {"t": "save", "name": args.save_as}, ("saved", "shot_error"))
    if reply["t"] == "shot_error":
        sys.exit(f"the save failed: {reply.get('error')}")
    deadline = time.time() + args.timeout
    last_size, since = None, None
    while time.time() < deadline:
        if path.exists():
            size = path.stat().st_size
            if size != last_size:
                last_size, since = size, time.time()
            elif time.time() - since >= 1.0:
                log(f"saved to {path}")
                return path
        time.sleep(0.25)
    sys.exit(f"the save never appeared at {path}")


def main():
    args = parse_args()
    out = args.out or CACHE / "captures" / args.name
    out.mkdir(parents=True, exist_ok=True)
    grab = None
    missing = None  # the setup's parts the mod couldn't build; None when no setup was sent
    census = None  # the busy-inserter counts of --census; None when it isn't asked for
    scene_placed = None  # how many entities the scene placed, when the scene says
    with session(args) as save:
        if args.fast_replace_table:
            x, y = (float(v) for v in args.at.split(","))
            rel = "capture/fast-replace.json"
            target = instance_dir(args) / "write" / "script-output" / rel
            if target.exists():
                target.unlink()
            run = f"{os.getpid()}-{time.time_ns()}"  # unique to this run: a repeat of the request is the same run
            reply = request(args, {"t": "fast_replace", "x": x, "y": y, "path": rel, "run": run},
                            ("fast_replace_done", "shot_error"))
            if reply["t"] == "shot_error":
                sys.exit(f"the fast-replace table failed: {reply.get('error')}")
            deadline = time.time() + args.timeout
            while not target.exists() and time.time() < deadline:
                time.sleep(0.25)
            if not target.exists():
                sys.exit(f"the fast-replace table never appeared at {target}")
            shutil.copyfile(target, out / "fast_replace.json")
            log(f"fast-replace table: {reply.get('rows')} rows in {out / 'fast_replace.json'}"
                + (f" (failed: {reply['failed']})" if reply.get("failed") else ""))
            return
        if args.setup_case:
            # The player goes to the case's spot first, as look.py does, so the setup clears and builds round it.
            move_player(args)
            if args.setup_spec:
                x, y = (float(v) for v in args.at.split(","))
                reply = request(args, dict(args.setup_spec, t="setup", x=x, y=y), ("setup_done", "shot_error"))
                if reply["t"] == "shot_error":
                    sys.exit(f"the case's setup failed: {reply.get('error')}")
                missing = reply.get("missing") or []
                log(f"set up case {args.setup_case}" + (f" (not given: {', '.join(missing)})" if missing else ""))
                time.sleep(0.5)  # the bridge sends the new entities
        if args.scene:
            scene_placed = paint_scene(args, args.scene, args.scene_at or args.at).get("placed")
        if args.place:
            x, y = (float(v) for v in args.at.split(","))
            reply = request(args, {"t": "setup", "x": x, "y": y, "place": args.place}, ("setup_done", "shot_error"))
            if reply["t"] == "shot_error":
                sys.exit(f"--place failed: {reply.get('error')}")
            unplaced = reply.get("missing") or []  # not the setup's `missing`, which capture.json keeps
            log(f"placed {len(args.place)} entities" + (f" (not placed: {', '.join(unplaced)})" if unplaced else ""))
            time.sleep(0.5)  # the bridge sends the new entities
        set_daytime(args, args.daytime or 0)
        # Our client's character (and so its build reach) is where the bridge says the player is.
        if args.window_grab or args.hand:
            move_player(args)
            time.sleep(0.5)  # the bridge sends the player's position every 2 ticks
            log(f"the game's player moved to {args.at}")
        if args.game_only:
            time.sleep(10 if args.burst else 3)  # let the game settle after loading (smoke needs time to fill the air)
        if args.census is not None:
            census = take_census(args, out)
        if args.burst:
            if not args.game_only:
                sys.exit("--burst needs --game-only")
            take_burst(args, out)
            if args.background:
                request(args, {"t": "stop_machines"}, ("machines_stopped",))
                time.sleep(14)  # the smoke lasts 600 ticks
                shot, _ = take_screenshot(args, args.name + "-background", args.at, args.zoom, args.size, 0, args.daytime or 0)
                shutil.copyfile(shot, out / "background.png")
                log(f"background in {out / 'background.png'}")
            return
        if args.game_only:
            shot, tick = take_screenshot(args, args.name, args.at, args.zoom, args.size, args.water_tick,
                                         args.daytime or 0, args.hand)
            shutil.copyfile(shot, out / "game.png")
        else:
            tick = capture_pair(args, out, args.name, args.at, args.zoom, args.size, args.water_tick,
                                args.daytime, args.hand, args.cursor)
        if args.save_as:
            save_game(args)
        grab = grab_window(args, out) if args.window_grab else None
    (out / "capture.json").write_text(json.dumps({
        "save": str(save), "at": args.at, "zoom": args.zoom, "size": args.size, "game_tick": tick,
        "daytime": args.daytime, "window_grab": grab, "setup_case": args.setup_case, "setup_missing": missing,
        "census": census, "scene_placed": scene_placed,
    }, indent=1))
    if args.game_only:
        log(f"game screenshot in {out / 'game.png'}")
        return
    r = subprocess.run([sys.executable, "-I", TOOLS / "diff.py", out / "game.png", out / "ours.png", "--out", out])
    log(f"results in {out}")
    sys.exit(r.returncode)


if __name__ == "__main__":
    main()
