#!/bin/bash
# Check a built FireCraft.app on a Mac: the signature is valid, both architectures are in it,
# and each starts and keeps running (the Intel one under Rosetta on an Apple silicon Mac).
# The release workflow runs it after the macOS build; screenshots and logs go to OUT_DIR.
# Only the signature and the start decide the result. The description of the Mac and FireCraft's own
# report (fonts, graphics; apps/firecraft/src/report.rs) are there to read.
#
# Usage: scripts/macos-smoke-test.sh [APP] [OUT_DIR]
#   APP      default dist/macos-release/FireCraft.app
#   OUT_DIR  default target/macos-smoke-test
set -uo pipefail
cd "$(dirname "$0")/.."
app=${1:-dist/macos-release/FireCraft.app}
out=${2:-target/macos-smoke-test}
bin=$app/Contents/MacOS/firecraft
mkdir -p "$out"
failed=0

codesign --verify --deep --strict --verbose=2 "$app" || failed=1
codesign --display --verbose=2 "$app" 2>&1 | grep -E '^(Identifier|Format|Authority|Signature|TeamIdentifier|Runtime)' || true
# Gatekeeper accepts only Developer ID signatures that Apple has notarized.
spctl --assess --type execute --verbose=2 "$app" 2>&1 ||
    echo "(Gatekeeper would ask before the first open: expected for an ad hoc signature)"
{
    sw_vers
    echo "Machine: $(uname -m), $(sysctl -n hw.model 2>/dev/null), $(sysctl -n machdep.cpu.brand_string 2>/dev/null)"
    echo "Languages: $(defaults read -g AppleLanguages 2>/dev/null | tr -d '\n ')"
    system_profiler SPDisplaysDataType 2>/dev/null
} | tee "$out/mac.txt"
archs=$(lipo -archs "$bin")
echo "Architectures: $archs"

for arch in $archs; do
    if ! arch "-$arch" /usr/bin/true 2>/dev/null; then
        echo "$arch: can't run on this Mac (no Rosetta?), skipped"
        continue
    fi
    log=$out/$arch.log
    # No terminal here, so FireCraft also logs to ~/Library/Logs/FireCraft.log.
    FIRECRAFT_REPORT=1 arch "-$arch" "$bin" >"$log" 2>&1 &
    pid=$!
    sleep 25
    if kill -0 "$pid" 2>/dev/null; then
        echo "$arch: running after 25 s"
        screencapture -x "$out/$arch.png" 2>/dev/null || echo "(no screenshot)"
        kill "$pid"
        wait "$pid" 2>/dev/null
    else
        wait "$pid"
        echo "$arch: exited early (status $?)" >&2
        failed=1
    fi
    cat "$log"
    [ -f ~/Library/Logs/FireCraft.log ] && tee "$out/$arch-FireCraft.log" <~/Library/Logs/FireCraft.log
done
exit $failed
