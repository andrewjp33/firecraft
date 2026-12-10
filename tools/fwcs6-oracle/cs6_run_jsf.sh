#!/bin/bash
# Run a Fireworks JavaScript (.jsf) in a fresh, headless Fireworks CS6 and wait for it.
#
#   CS6_PREFIX=~/Documents/work/CS6 tools/fwcs6-oracle/cs6_run_jsf.sh DIR script.jsf
#
# The script lives in DIR and must create DIR/done.txt when it has finished (and may write what
# it found there), then call fw.quitApplication(). Prints done.txt. Like cs6_inspect.sh it uses
# the prefix itself, so it refuses to run while CS6 is open in it.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/cs6_lib.sh"
cs6_build_helper || exit 1
if cs6_running; then cs6_busy_message; exit 1; fi
O=$(cd "$1" && pwd); [ -e "$O/done.txt" ] && rm "$O/done.txt"
# Scripts must be passed as Windows paths (backslashes) or Fireworks ignores them.
JSF=$(winepath -w "$O/$2")
cd "$CS6_DIR"
xvfb-run -a -s "-screen 0 1600x1000x24" bash -c '
  wine Fireworks.exe "$1" & P=$!
  wine "$2" nofonts & H=$!
  for i in $(seq 1 60); do sleep 2; [ -f "$3/done.txt" ] && break; done
  sleep 2; kill $P $H 2>/dev/null; wineserver -k; true' _ "$JSF" "$CS6_HELPER" "$O" >/dev/null 2>&1
if [ -f "$O/done.txt" ]; then cat "$O/done.txt"; else echo "no done.txt: the script failed or CS6 is stuck on a dialog" >&2; exit 1; fi
