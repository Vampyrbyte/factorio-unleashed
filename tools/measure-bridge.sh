#!/usr/bin/env bash
# Measures the bridge's cost to the game and the client's latency, against a headless server.
#
#   tools/measure-bridge.sh [SAVE] [SECONDS]
#
# Starts a headless Factorio server on a copy of SAVE (default: ~/factorio/saves/unleashed-dev.zip)
# with the bridge's UDP and RCON, never pausing, connects the client, turns the bridge's profiler on,
# and after SECONDS (default 40) prints:
#   - the game's UPS over the run (from RCON),
#   - the bridge's per-module cost per tick (/f3d-status after /f3d-profile),
#   - the client's frame times and net->frame latency (datagram arrival to frame submission).
#
# CLIENT_ARGS adds client options (e.g. CLIENT_ARGS="--zoom 0.25").
# CLIENT overrides the client binary (e.g. client/target/release/unleashed).
# Needs: FACTORIO (default ~/factorio), the bridge repo's venv for rcon.py (BRIDGE, default
# ../Unleashed-Bridge next to this repo), and a built client (cargo build in client/).
# Nothing in ~/factorio is changed except the usual log; the save is copied first.
set -euo pipefail

repo=$(cd "$(dirname "$0")/.." && pwd)
factorio=${FACTORIO:-$HOME/factorio}
bridge=${BRIDGE:-$(cd "$repo/.." && pwd)/Unleashed-Bridge}
save=${1:-$factorio/saves/unleashed-dev.zip}
seconds=${2:-40}
client=${CLIENT:-$repo/client/target/debug/unleashed}
port=${UDP_PORT:-34200}
rcon_port=${RCON_PORT:-34198}

work=$(mktemp -d)
trap 'pkill -INT -f "start-server $work/save.zip" 2>/dev/null || true; sleep 2; rm -rf "$work"' EXIT

cp "$save" "$work/save.zip"
password=$(head -c 12 /dev/urandom | base64 | tr -dc A-Za-z0-9)
python3 -I - "$factorio/data/server-settings.example.json" "$work/server-settings.json" <<'EOF'
import json, sys
d = json.load(open(sys.argv[1]))
d.update(auto_pause=False, visibility={"public": False, "lan": False}, require_user_verification=False)
json.dump(d, open(sys.argv[2], "w"), indent=1)
EOF
rcon() { "$bridge/.venv/bin/python" "$bridge/tools/live/rcon.py" --port "$rcon_port" --password "$password" "$@"; }
# The game tick, retried until RCON gives a number back.
game_tick() {
  local t
  for _ in 1 2 3 4 5; do
    t=$(rcon "/sc rcon.print(game.tick)" 2>/dev/null | tr -dc 0-9)
    [[ -n $t ]] && { echo "$t"; return; }
    sleep 0.2
  done
  echo "RCON gave no tick" >&2
  exit 1
}

"$factorio/bin/x64/factorio" --start-server "$work/save.zip" --server-settings "$work/server-settings.json" \
  --enable-lua-udp "$port" --rcon-port "$rcon_port" --rcon-password "$password" > "$work/server.log" 2>&1 &
for _ in $(seq 1 90); do
  grep -q "to(InGame)" "$work/server.log" && break
  sleep 1
done
grep -q "to(InGame)" "$work/server.log" || { echo "the server didn't start:"; tail -20 "$work/server.log"; exit 1; }

timeout -s INT $((seconds + 15)) "$client" --bridge "$port" ${CLIENT_ARGS:-} > "$work/client.log" 2>&1 &
sleep 8
rcon /f3d-profile > /dev/null
t1=$(game_tick); s1=$(date +%s.%N)
sleep "$seconds"
t2=$(game_tick); s2=$(date +%s.%N)
rcon /f3d-status > "$work/status.txt"

echo "== game"
python3 -I -c "print(f'UPS {($t2 - $t1) / ($s2 - $s1):.2f} over {$s2 - $s1:.0f} s (ticks {$t1}..{$t2})')"
echo "== bridge (/f3d-status)"
cat "$work/status.txt"
echo "== server log (warnings and errors)"
grep -iE "error|warn|slow" "$work/server.log" | grep -v "Checksum" | tail -10 || true
echo "== client (last 5 s)"
grep "fps" "$work/client.log" | tail -5 | sed -E 's/^\[[^]]+\] //'
