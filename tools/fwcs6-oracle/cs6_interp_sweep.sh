#!/bin/bash
# tools/fwmx-oracle/interp_sweep.sh for files from Fireworks CS versions: re-saves them in
# Fireworks CS6 (Wine, headless) once per `EditTransformMode` (1 Bicubic, 2 Bilinear, 3 Soft,
# 4 Nearest Neighbor) and counts the pixels that differ from each file's stored image.
#
#   CS6_PREFIX=~/Documents/work/CS6 tools/fwcs6-oracle/cs6_interp_sweep.sh OUT_DIR file.png...
#
# Prints one line per file (differing pixels per setting, in brackets those more than a few levels
# off) and writes OUT_DIR/sweep.tsv, with the same verdicts. The preferences file is backed up
# and restored. Refuses to run while CS6 is open in the prefix (shared with the user).
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
. "$HERE/cs6_lib.sh"
cs6_build_helper || exit 1
if cs6_running; then cs6_busy_message; exit 1; fi
OUT=$(mkdir -p "$1" && cd "$1" && pwd); shift
PREFS=$(find "$CS6_PREFIX/drive_c/users" -name "Fireworks CS6 Preferences.txt" 2>/dev/null | head -1)
[ -f "$PREFS" ] || { echo "no Fireworks CS6 Preferences.txt in $CS6_PREFIX" >&2; exit 1; }
cp "$PREFS" "$OUT/prefs_backup.txt"
trap 'cp "$OUT/prefs_backup.txt" "$PREFS"' EXIT

FILES=("$@")
for f in "${FILES[@]}"; do cp "$f" "$OUT/"; done
for mode in 1 2 3 4; do
  D="$OUT/mode$mode"; mkdir -p "$D"; for f in "$D"/cs6_*.png "$D/done.txt"; do [ -e "$f" ] && rm "$f"; done
  python3 - "$PREFS" "$mode" <<'EOF'
import re, sys
p, v = sys.argv[1], sys.argv[2]
s = open(p, encoding='latin-1').read()
s = re.sub(r'(<key>EditTransformMode</key>\s*<integer>)\d+(</integer>)', r'\g<1>' + v + r'\g<2>', s)
open(p, 'w', encoding='latin-1').write(s)
EOF
  U="file:///Z|$OUT/"; V="file:///Z|$D/"
  LIST=$(for f in "${FILES[@]}"; do printf '"%s",' "$(basename "$f")"; done); LIST="[${LIST%,}]"
  cat > "$D/sweep.jsf" <<EOF
var files = $LIST;
for (var i = 0; i < files.length; i++) {
  try {
    fw.openDocument("$U" + files[i], false);
    var dom = fw.getDocumentDOM();
    fw.saveDocument(dom, "${V}cs6_" + files[i]);
    fw.closeDocument(dom, false);
  } catch (e) {}
}
Files.createFile("${V}done.txt", ".txt", "FWMX");
fw.quitApplication();
EOF
  (cd "$CS6_DIR" && JSF=$(winepath -w "$D/sweep.jsf") && xvfb-run -a -s "-screen 0 1600x1000x24" bash -c '
    wine Fireworks.exe "$1" & P=$!
    wine "$2" nofonts & H=$!
    for i in $(seq 1 120); do sleep 2; [ -f "$3/done.txt" ] && break; done
    sleep 2; kill $P $H 2>/dev/null; wineserver -k; true' _ "$JSF" "$CS6_HELPER" "$D") >/dev/null 2>&1
done

name() { case $1 in 1) echo bicubic;; 2) echo bilinear;; 3) echo soft;; 4) echo nearest;; esac; }
printf "file\tbicubic\tbilinear\tsoft\tnearest\tverdict\n" > "$OUT/sweep.tsv"
for f in "${FILES[@]}"; do
  b=$(basename "$f"); counts=(); near=(); line="$b"
  for mode in 1 2 3 4; do
    g="$OUT/mode$mode/cs6_$b"
    if [ -f "$g" ]; then
      c=$(compare -metric AE "$f" "$g" null: 2>&1 | cut -d' ' -f1)
      # Also within a few levels: a re-render can round a transformed symbol slightly
      # differently (hd.png: Bilinear, 773 pixels off by 1-5 levels).
      n=$(compare -metric AE -fuzz 3% "$f" "$g" null: 2>&1 | cut -d' ' -f1)
    else c=NA; n=NA; fi
    counts+=("$c"); near+=("$n"); line="$line\t$c ($n)"
  done
  exact=(); close=()
  for mode in 1 2 3 4; do
    [ "${counts[$((mode-1))]}" = 0 ] && exact+=("$(name $mode)")
    [ "${near[$((mode-1))]}" = 0 ] && close+=("$(name $mode)")
  done
  uniq=$(printf '%s\n' "${counts[@]}" | sort -u | wc -l)
  if [ "${#exact[@]}" = 4 ] || { [ "$uniq" = 1 ] && [ "${counts[0]}" != NA ]; }; then verdict="same for all settings"
  elif [ "${#exact[@]}" -ge 1 ]; then verdict="saved with: ${exact[*]}"
  elif [ "${#close[@]}" = 1 ]; then verdict="saved with: ${close[*]} (within a few levels)"
  else verdict="no match"; fi
  printf "%b\n" "$line\t$verdict" | tee -a "$OUT/sweep.tsv"
done
