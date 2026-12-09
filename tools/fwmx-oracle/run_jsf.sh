#!/bin/bash
# Run a script in the real Fireworks MX (under Wine, on a private headless display) and print
# what it logged.
#
#   WINEPREFIX=~/.wine tools/fwmx-oracle/run_jsf.sh DIR body.js
#
# The body runs inside a try block with `U` (DIR as a file URL, ending in "/") and `L(s)` (add a
# line to the log) defined; open documents with fw.openDocument(U + "name.png", false) and save
# results with fw.saveDocument(dom, U + "out.png"). Fireworks quits when the body is done. The log
# is DIR/log.txt; the generated script DIR/run.jsf. FWMX_DIR defaults to
# ~/Documents/work/Fireworks MX.
set -u
: "${WINEPREFIX:?set WINEPREFIX to a prefix with Fireworks MX registered}"
export WINEPREFIX WINEDEBUG=-all
FWMX_DIR=${FWMX_DIR:-"$HOME/Documents/work/Fireworks MX"}
O=$(cd "$1" && pwd); U="file:///Z|$O/"; [ -e "$O/log.txt" ] && rm "$O/log.txt"
{ echo "var U = \"$U\"; var log = \"\"; function L(s) { log += s + \"\\n\"; }"
  echo "try {"; cat "$2"; echo "} catch (e) { L('TOP ERR ' + e); }"
  echo "Files.createFile(U + 'log.txt', '.txt', 'FWMX'); var f = Files.open(U + 'log.txt', true); f.write(log); f.close(); fw.quitApplication();"
} > "$O/run.jsf"
cd "$FWMX_DIR"
# Scripts must be passed as Windows paths (backslashes) or Fireworks ignores them.
xvfb-run -a -s "-screen 0 1280x1024x24" bash -c "
wine Fireworks.exe \"\$(winepath -w '$O/run.jsf')\" 2>/dev/null & P=\$!
for i in \$(seq 1 120); do sleep 2; [ -f '$O/log.txt' ] && break; done
sleep 1; kill \$P 2>/dev/null; wineserver -k; true" >/dev/null 2>&1
cat "$O/log.txt"
