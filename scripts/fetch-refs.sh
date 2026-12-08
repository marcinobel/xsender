#!/usr/bin/env bash
# Fetch pinned reference sources into .refs/ (git-ignored) and build the
# patched grblHAL simulator used by the xsender test suite.
#
#   scripts/fetch-refs.sh            # simulator + gSender reference checkout
#   scripts/fetch-refs.sh sim        # simulator only
#
# Needs: git, cmake, a C compiler. Nothing from .refs/ is committed or shipped:
# gSender is GPL-3.0 and is used only as a test oracle and feature reference.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REFS="$ROOT/.refs"
mkdir -p "$REFS"

SIM_REPO=https://github.com/grblHAL/Simulator.git
SIM_REV=796372afc8a9f0e8794b1df4c019e270ea7e6275
CORE_REV=977ba560ee0742a86615e58f0330b19a3f828f00
SD_REV=5f269327179404a2293a0a8d5e25998b9a68877e
GSENDER_REPO=https://github.com/Sienci-Labs/gsender.git
GSENDER_REV=19b19e3dced40df35d364c8ac8ac5b92cc0bd05f

checkout() { # dir repo rev
  local dir=$1 repo=$2 rev=$3
  if [ ! -d "$dir/.git" ]; then
    git init -q "$dir"
    git -C "$dir" remote add origin "$repo"
  fi
  if [ "$(git -C "$dir" rev-parse HEAD 2>/dev/null || true)" != "$rev" ]; then
    git -C "$dir" fetch -q --depth 1 origin "$rev"
    git -C "$dir" checkout -q --force FETCH_HEAD
  fi
}

build_sim() {
  local d="$REFS/Simulator"
  checkout "$d" "$SIM_REPO" "$SIM_REV"
  checkout "$d/src/grbl" https://github.com/grblHAL/core.git "$CORE_REV"
  checkout "$d/src/sdcard" https://github.com/grblHAL/Plugin_SD_card.git "$SD_REV"
  git -C "$d" checkout -q -- src/simulator.c
  git -C "$d" apply "$ROOT/sim/patches/0001-virtual-switches-and-probe.patch"
  cmake -S "$d" -B "$d/build" -DCMAKE_BUILD_TYPE=Release >/dev/null
  cmake --build "$d/build" --target grblHAL_sim -j 8 >/dev/null
  # A 4-axis (XYZA) build for rotary tests.
  cmake -S "$d" -B "$d/build4" -DCMAKE_BUILD_TYPE=Release -DCMAKE_C_FLAGS="-DN_AXIS=4" >/dev/null
  cmake --build "$d/build4" --target grblHAL_sim -j 8 >/dev/null
  echo "simulator: $d/build/grblHAL_sim (and 4-axis: $d/build4/grblHAL_sim)"
}

case "${1:-all}" in
  sim) build_sim ;;
  all)
    build_sim
    checkout "$REFS/gsender" "$GSENDER_REPO" "$GSENDER_REV"
    echo "gsender:   $REFS/gsender"
    ;;
  *) echo "usage: $0 [sim|all]" >&2; exit 2 ;;
esac
