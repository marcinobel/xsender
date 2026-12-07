#!/bin/sh
# Regenerates tests/data/gsender-oracle.json from gSender's own G-code reader.
# Needs .refs/gsender (scripts/fetch-refs.sh all) and Node.js; downloads esbuild via npx.
set -eu
root=$(cd "$(dirname "$0")/../.." && pwd)
g="$root/.refs/gsender"
out="$root/target/gsender-oracle"
mkdir -p "$out"
npx --yes esbuild@0.25.12 "$root/scripts/gsender-oracle/entry.ts" --bundle --platform=node --format=cjs \
  --alias:app="$g/src/app/src" --log-level=warning --outfile="$out/oracle.cjs"
node "$out/oracle.cjs" "$g/examples/gcode" > "$root/crates/xsender-gcode/tests/data/gsender-oracle.json"
echo "wrote crates/xsender-gcode/tests/data/gsender-oracle.json"
