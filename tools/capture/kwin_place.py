"""Places windows side by side on one output with a KWin script (KDE Plasma, X11 or Wayland).

    with SideBySide("DP-1") as place:
        place.update(left_pid, right_pid)   # again whenever a window is replaced

The script finds each window by its process id, both the ones already open and ones that open
later, and gives the left one the left half of the output and the right one the right half.
Without KWin (another desktop) it logs once and does nothing: the windows stay where they open.
"""
import json
import shutil
import subprocess
import tempfile
from pathlib import Path

NAME = "unleashed-side-by-side"

SCRIPT = """
const output = %(output)s;
const places = %(places)s;  // pid -> 0 (left half) or 1 (right half)
function place(w) {
    const half = places[w.pid];
    if (half === undefined || !w.normalWindow) return;
    const screen = workspace.screens.find(s => s.name === output);
    if (!screen) return;
    const g = screen.geometry;
    const width = Math.floor(g.width / 2);
    if (w.setMaximize) w.setMaximize(false, false);
    w.fullScreen = false;
    w.frameGeometry = {x: g.x + half * width, y: g.y, width: width, height: g.height};
}
workspace.windowList().forEach(place);
workspace.windowAdded.connect(place);
"""


def _qdbus():
    return shutil.which("qdbus6") or shutil.which("qdbus")


class SideBySide:
    def __init__(self, output, log=print):
        self.output = output
        self.log = log
        self.qdbus = _qdbus()
        self.dir = tempfile.TemporaryDirectory(prefix="unleashed-kwin-")
        self.warned = False

    def _call(self, path, method, *args):
        return subprocess.run([self.qdbus, "org.kde.KWin", path, method, *map(str, args)],
                              capture_output=True, text=True, timeout=5)

    def _unload(self):
        if self.qdbus:
            self._call("/Scripting", "org.kde.kwin.Scripting.unloadScript", NAME)

    def update(self, left_pid, right_pid):
        """(Re)places the two processes' windows: left_pid's on the left half, right_pid's on the right."""
        if not self.qdbus:
            return self._warn("no qdbus6/qdbus")
        self._unload()
        places = {int(p): half for half, p in enumerate((left_pid, right_pid)) if p}
        path = Path(self.dir.name) / "place.js"
        path.write_text(SCRIPT % {"output": json.dumps(self.output), "places": json.dumps(places)})
        r = self._call("/Scripting", "org.kde.kwin.Scripting.loadScript", path, NAME)
        if r.returncode != 0 or not r.stdout.strip().lstrip("-").isdigit() or int(r.stdout) < 0:
            return self._warn(f"KWin didn't load the script ({(r.stderr or r.stdout).strip()})")
        r = self._call(f"/Scripting/Script{int(r.stdout)}", "org.kde.kwin.Script.run")
        if r.returncode != 0:
            self._warn(f"KWin didn't run the script ({r.stderr.strip()})")

    def _warn(self, why):
        if not self.warned:
            self.log(f"can't place the windows side by side on {self.output}: {why}")
            self.warned = True

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self._unload()
        self.dir.cleanup()
