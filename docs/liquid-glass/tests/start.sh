#!/usr/bin/env bash
# usage: start.sh NAME [FILE.pen]
# Starts this checkout's Quill as a private instance for one test. Its address file goes to out/NAME/home, so
# it neither sees nor disturbs a Quill you have open. Then: QUILL_HOME=out/NAME/home python pc.py tools
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
APP="$HERE/../../../app/target/debug/quill"
HOMEDIR="$HERE/out/$1/home"
mkdir -p "$HOMEDIR"
rm -f "$HOMEDIR/.quill/agent.json"
shift_file="${2:-}"
(HOME="$HOMEDIR" USERPROFILE="$HOMEDIR" "$APP" --background --private $shift_file >"$HERE/out/$1/app.log" 2>&1 &)
for i in $(seq 1 60); do [ -f "$HOMEDIR/.quill/agent.json" ] && break; sleep 0.5; done
QUILL_HOME="$HOMEDIR" python "$HERE/pc.py" open_document '{}' >/dev/null
echo "started $1: QUILL_HOME=$HOMEDIR"
