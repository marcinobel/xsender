#!/bin/sh
# Takes proof screenshots of the xsender window against the grblHAL simulator.
# Usage: scripts/ui-screenshots.sh [out_dir]   (default docs/screenshots)
# Needs: cargo build -p xsender -p xsender-ui; scripts/fetch-refs.sh all.
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$root/docs/screenshots}
bin="$root/target/debug"
work=$(mktemp -d /tmp/xsui.XXXXXX)
export XSENDER_HOME="$work/home" XSENDER_SOCKET="$work/d.sock"
mkdir -p "$out" "$XSENDER_HOME"
port=$((23500 + $$ % 400))
cleanup() { kill "$sim_pid" "$daemon_pid" 2>/dev/null || true; }
trap cleanup EXIT INT TERM

"$bin/xsender" sim --port "$port" --probe=-1000,1000,-1000,1000,-75 >"$work/sim.log" 2>&1 &
sim_pid=$!
"$bin/xsender" daemon >"$work/daemon.log" 2>&1 &
daemon_pid=$!
sleep 1.5
x() { "$bin/xsender" --compact "$@" >/dev/null; }

x connect tcp=127.0.0.1:$port
for s in 22=1 20=1 130=300 131=300 132=100 110=3000 111=3000 112=1500; do
  x settings_set key=${s%%=*} value=${s#*=}
done
x home
x goto x=-240 y=-40 z=-40 machine=true
sleep 3
x zero
demo="$root/.refs/gsender/examples/gcode/tball/tball.gcode"
x file_load path="$demo"
x macro_save name="Probe Z" gcode='G91 G38.2 Z-30 F150
G0 Z2
G90'
x macro_save name="Go to safe height" gcode='G53 G0 Z-1'

shot() { "$bin/xsender-ui" --screenshot "$out/$1.png" --after "${3:-4}" --tab "$2" --size 1600x1000; }

shot 01-loaded control
x job_run
sleep 6
shot 02-running control
x job_pause
sleep 2
shot 03-paused probe
shot 04-macros macros 3
shot 05-settings settings 4
shot 06-tools tools 3
x job_stop
sleep 3
# An agent asks to move, through MCP; the window must ask the person.
( printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"demo-agent","version":"1"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"goto","arguments":{"x":0,"y":0,"z":5}}}'
  sleep 20 ) | "$bin/xsender" mcp >"$work/mcp.log" 2>&1 &
sleep 2
shot 07-agent-approval control 3
x deny 1 || true
echo "screenshots in $out"
