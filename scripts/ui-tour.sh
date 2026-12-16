#!/bin/sh
# Draws the places in the xsender window to PNG files: every tab and Tools,
# Settings and Info page, and the cards, dialogs, menus and machine states
# listed in apps/xsender-ui/tests/ui_tour.rs, at wide, laptop and narrow
# sizes, dark and light, comfortable and shop floor. For design reviews and
# audits. It uses made-up machine states in the offline test window, so it
# needs no simulator and no machine. For shots against the simulator, use
# scripts/ui-screenshots.sh.
#
# Usage: scripts/ui-tour.sh [out_dir]          (default target/ui-tour)
#        UI_TOUR_ONLY=a27 scripts/ui-tour.sh  (only scenes whose name has "a27")
# A full run empties the folder's PNGs first, so no stale shot is left, and
# lists its shots in <out_dir>/index.txt (a filtered run: index-<filter>.txt).
# It only ever empties a folder the tour made (marked by a .ui-tour file), and
# refuses any other folder that is not empty, such as docs/screenshots.
# A scene that can no longer be reached (a label changed) is named at the end
# and the run fails.
# The normal test run does not build the tour (test = false); to check that it
# still compiles: cargo test -p xsender-ui --test ui_tour --no-run
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$root/target/ui-tour}
mkdir -p "$out"
out=$(cd "$out" && pwd)
if [ ! -e "$out/.ui-tour" ]; then
  if [ -n "$(ls -A "$out")" ]; then
    echo "ui-tour: $out is not empty and was not made by the tour; choose another folder" >&2
    exit 1
  fi
  touch "$out/.ui-tour"
fi
if [ -z "${UI_TOUR_ONLY:-}" ]; then
  rm -f "$out"/*.png "$out"/index*.txt
fi
# A made-up settings folder: the About page shows its path, and the shots
# should not show the real home folder.
home=/tmp/xsender-ui-tour/.xsender
mkdir -p "$home"
export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
XSENDER_HOME="$home" UI_TOUR_OUT="$out" cargo test --manifest-path "$root/Cargo.toml" -p xsender-ui --test ui_tour -- --nocapture
