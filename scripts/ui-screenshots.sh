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
# `xsender sim` starts grblHAL_sim as a child that outlives it and ignores
# SIGTERM, so kill that child too (matched by this run's own settings folder).
cleanup() {
  kill "$sim_pid" "$daemon_pid" 2>/dev/null || true
  pkill -KILL -f "$work/home/sim" 2>/dev/null || true
}
trap cleanup EXIT INT TERM

"$bin/xsender" sim --port "$port" --probe=-1000,1000,-1000,1000,-75 >"$work/sim.log" 2>&1 &
sim_pid=$!
"$bin/xsender" daemon >"$work/daemon.log" 2>&1 &
daemon_pid=$!
sleep 1.5
x() { "$bin/xsender" --compact "$@" >/dev/null; }
# Waits up to 60 s for the machine to be Idle (the simulator can lag).
wait_idle() {
  i=0
  while [ $i -lt 120 ]; do
    "$bin/xsender" --compact status | grep -q '"state":"Idle"' && return 0
    sleep 0.5; i=$((i + 1))
  done
  echo "machine did not become Idle" >&2; return 1
}
# Prints the machine's resting state: "busy" while a job is being sent
# (job states are lower case) or the controller is not Idle or Alarm.
rest_state() {
  s=$("$bin/xsender" --compact status)
  case $s in
    *'"state":"running"'* | *'"state":"paused"'* | *'"state":"stopping"'*) echo busy ;;
    *'"state":"Idle"'*) echo Idle ;;
    *'"state":"Alarm"'*) echo Alarm ;;
    *) echo busy ;;
  esac
}
# Waits up to 60 s until no job is being sent and the controller has stayed
# Idle or in Alarm for 2 s, and prints which. A stopped job can report Idle,
# then drain its last moves and end in a reset alarm.
wait_settled() {
  i=0; same=0; last=
  while [ $i -lt 120 ]; do
    now=$(rest_state)
    if [ "$now" != busy ] && [ "$now" = "$last" ]; then same=$((same + 1)); else same=0; fi
    if [ $same -ge 4 ]; then echo "$now"; return 0; fi
    last=$now; sleep 0.5; i=$((i + 1))
  done
  echo "machine did not settle" >&2; return 1
}
# Waits up to 60 s until the job is paused at its M6 and the tool-change
# helper has begun this change: the daemon starts it only once the machine
# has stopped there, which the simulator can take seconds to report. A stopped
# job leaves the helper "active"; its count goes back to 0 when the next job
# starts and up to 1 when this change begins, so count 0 is not this change.
# A shot taken earlier shows the card still checking, and a step sent earlier
# is wiped when the change begins.
wait_tc_active() {
  i=0
  while [ $i -lt 120 ]; do
    if "$bin/xsender" --compact status | grep -q '"state":"paused"'; then
      t=$("$bin/xsender" --compact toolchange_status)
      case $t in
        *'"count":0,'* | *'"count":0}'*) ;;
        *'"active":true'*) return 0 ;;
      esac
    fi
    sleep 0.5; i=$((i + 1))
  done
  echo "tool change did not become active" >&2; return 1
}
# Waits up to 30 s until the tool-change helper lists step `$1` as done.
wait_tc_done() {
  i=0
  while [ $i -lt 60 ]; do
    "$bin/xsender" --compact toolchange_status | grep -q "\"done\":\[[^]]*\"$1\"" && return 0
    sleep 0.5; i=$((i + 1))
  done
  echo "tool-change step $1 not done" >&2; return 1
}
# Waits up to 30 s for alarm `$1`.
wait_alarm() {
  i=0
  while [ $i -lt 60 ]; do
    "$bin/xsender" --compact status | grep -q "\"alarm\":{\"code\":$1," && return 0
    sleep 0.5; i=$((i + 1))
  done
  echo "no alarm $1" >&2; return 1
}

# The simulator falls far behind real time on short moves and goes quiet for
# seconds; real boards answer within milliseconds.
x config_set patch.status_timeout_s=60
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
# The simulator locks up on tball.gcode near line 121 (it falls behind real
# time and stops answering), so the running shots use a simple demo.
x file_load path="$root/docs/samples/star.nc"
x job_run
sleep 1.5
shot 02-running control 3
x job_pause
sleep 1
shot 03-paused probe
shot 04-macros macros 3
shot 05-settings settings 4
shot 06-tools tools 3
x job_stop
wait_idle
# An agent asks to move, through MCP; the window must ask the person.
( printf '%s\n' \
  '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"demo-agent","version":"1"}}}' \
  '{"jsonrpc":"2.0","method":"notifications/initialized"}' \
  '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"goto","arguments":{"x":0,"y":0,"z":5}}}'
  sleep 20 ) | "$bin/xsender" mcp >"$work/mcp.log" 2>&1 &
sleep 2
shot 07-agent-approval control 3
x deny 1 || true
# Light look and the stacked layout for narrow or tall windows.
x config_set patch.ui_light=true
shot 08-light control 3
x config_set patch.ui_light=false
"$bin/xsender-ui" --screenshot "$out/09-narrow.png" --after 4 --tab control --size 800x900
# Tool change helper (flexible re-zero).
x config_set patch.toolchange.strategy=flexible
printf 'G21 G90\nG0 Z5\nG0 X5 Y5\nT2 M6\nG0 X10\nM30\n' >"$work/tc.nc"
x file_load path="$work/tc.nc"
wait_idle
x job_run
wait_tc_active
shot 10-tool-change control 3
x job_stop
x config_set patch.toolchange.strategy=pause
# The stopped job must be gone (not only the controller Idle) before the
# next run; a stop can end in a reset alarm.
if [ "$(wait_settled)" = Alarm ]; then x unlock || true; x home; wait_idle; fi
# Tool change with Pause, after "I changed the tool": the card asks for Z
# for the new tool, its buttons pinned at the foot (wide and stacked).
x job_run
wait_tc_active
x toolchange_step step=change
wait_tc_done change
shot 10b-tool-change-pause control 3
"$bin/xsender-ui" --screenshot "$out/10c-tool-change-pause-narrow.png" --after 3 --tab control --size 800x900
x job_stop
if [ "$(wait_settled)" = Alarm ]; then x unlock || true; x home; wait_idle; fi
# Machine profile and the Rotary page (TwoTrees TTC450 Ultra profile).
x machine_profile_set id=twotrees_ttc450_ultra
x config_set patch.rotary.show_tab=true
"$bin/xsender-ui" --screenshot "$out/11-machine.png" --after 3 --tab settings --page machine --size 1600x1000
printf '(Cylinder Dia: 40)\nG21 G90\nG0 Z25\nG0 X0 A0\nG1 Z18 F500\nG91\nG1 X60 A-2160 F3000\nG90\nG0 Z25\nM30\n' >"$work/rot.nc"
x file_load path="$work/rot.nc"
"$bin/xsender-ui" --screenshot "$out/12-rotary.png" --after 3 --tab tools --page rotary --size 1600x1000
# Look for the next shots: light or dark theme, set before each.
look() { x config_set patch.ui_light="$1"; }
run_star() { x file_load path="$root/docs/samples/star.nc"; wait_idle; x job_run; sleep 1.5; }
stop_job() { x job_stop || true; wait_settled >/dev/null; }

# Shop floor density while a job runs (gloves, distance), saved like any
# other setting.
look false
x config_set patch.ui_density=shop_floor
run_star
shot 13-shop-floor control 3
x config_set patch.ui_density=comfortable
# An alarm: a move past the soft limits ($20=1) stops with Alarm 2. The
# stop above may end in a reset alarm (3); start from a clean, homed machine.
x job_stop || true
if [ "$(wait_settled)" = Alarm ]; then x unlock || true; fi
x home
wait_settled >/dev/null
x console_send line='G53 G0 X-5000' || true
wait_alarm 2
shot 14-alarm control 3
x unlock || true
x home || true
wait_idle
# Light look while running, and the stacked layout while running.
look true
run_star
shot 15-light-running control 3
look false
"$bin/xsender-ui" --screenshot "$out/16-narrow-running.png" --after 3 --tab control --size 800x900
stop_job
# No machine connected: the connect card.
x disconnect
"$bin/xsender-ui" --screenshot "$out/17-disconnected.png" --after 3 --tab control --size 1600x1000
echo "screenshots in $out"
