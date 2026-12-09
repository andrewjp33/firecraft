#!/bin/bash
# Which Interpolation preference each Fireworks PNG was saved with. Fireworks MX draws symbol
# instances with its preference of the moment and records none in the file; only the stored flat
# image shows it. This re-saves the files in Fireworks MX (Wine, headless) once per setting of
# `EditTransformMode` (1 Bicubic, 2 Bilinear, 3 Soft, 4 Nearest Neighbor) and counts the pixels
# that differ from each file's stored image:
#
#   WINEPREFIX=~/.wine tools/fwmx-oracle/interp_sweep.sh OUT_DIR file.png...
#
# Prints one line per file (differing pixels per setting, in brackets those more than a few levels
# off, and the verdict) and writes OUT_DIR/sweep.tsv. A setting that reproduces the stored image
# exactly (0 pixels), or alone within a few levels (a re-render can round a skewed symbol a little
# differently), is the one the file was saved with; if all settings give the same image,
# interpolation doesn't show in it. The preferences file is backed up and restored, whatever
# happens. FWMX_DIR defaults to ~/Documents/work/Fireworks MX.
set -u
: "${WINEPREFIX:?set WINEPREFIX to the prefix with Fireworks MX registered}"
export WINEPREFIX WINEDEBUG=-all
FWMX_DIR=${FWMX_DIR:-"$HOME/Documents/work/Fireworks MX"}
HERE=$(cd "$(dirname "$0")" && pwd)
OUT=$(mkdir -p "$1" && cd "$1" && pwd); shift
# Every Fireworks MX in this prefix would be stopped by the cleanup (wineserver -k).
if pgrep -x Fireworks.exe >/dev/null; then
  echo "Fireworks MX is running (PIDs: $(pgrep -x Fireworks.exe | tr '\n' ' ')); close it first." >&2
  exit 1
fi
PREFS=$(find "$WINEPREFIX/drive_c/users" -name "Fireworks MX Preferences.txt" 2>/dev/null | head -1)
[ -f "$PREFS" ] || { echo "no Fireworks MX Preferences.txt in $WINEPREFIX" >&2; exit 1; }
cp "$PREFS" "$OUT/prefs_backup.txt"
trap 'cp "$OUT/prefs_backup.txt" "$PREFS"' EXIT

FILES=("$@")
for f in "${FILES[@]}"; do cp "$f" "$OUT/"; done
for mode in 1 2 3 4; do
  D="$OUT/mode$mode"; mkdir -p "$D"; for f in "$D"/fw_*.png "$D/done.txt"; do [ -e "$f" ] && rm "$f"; done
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
    fw.saveDocument(dom, "${V}fw_" + files[i]);
    fw.closeDocument(dom, false);
  } catch (e) {}
}
Files.createFile("${V}done.txt", ".txt", "FWMX");
fw.quitApplication();
EOF
  # Scripts must be passed as Windows paths. Missing Fonts dialogs: "No Change" is clicked every
  # few seconds (its place on a 1280x1024 screen).
  (cd "$FWMX_DIR" && xvfb-run -a -s "-screen 0 1280x1024x24" bash -c "
    wine Fireworks.exe \"\$(winepath -w '$D/sweep.jsf')\" 2>/dev/null & P=\$!
    for i in \$(seq 1 150); do
      sleep 2; [ -f '$D/done.txt' ] && break
      python3 -I '$HERE/xin.py' click 832 652 >/dev/null 2>&1
    done
    sleep 1; kill \$P 2>/dev/null; wineserver -k; true") >/dev/null 2>&1
done

name() { case $1 in 1) echo bicubic;; 2) echo bilinear;; 3) echo soft;; 4) echo nearest;; esac; }
printf "file\tbicubic\tbilinear\tsoft\tnearest\tverdict\n" > "$OUT/sweep.tsv"
for f in "${FILES[@]}"; do
  b=$(basename "$f"); counts=(); near=(); line="$b"
  for mode in 1 2 3 4; do
    g="$OUT/mode$mode/fw_$b"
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
