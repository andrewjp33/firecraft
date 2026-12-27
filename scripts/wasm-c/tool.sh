#!/bin/sh
# Compiles C for the browser build (libwebp, for WebP export). Rust has no C compiler or C library
# for wasm32-unknown-unknown: this finds an LLVM that can write WebAssembly (Apple's can't) and adds
# the few headers libwebp needs (include/; crates/wasm-libc has the functions behind them).
# Cargo runs it as `cc` and `ar`, see .cargo/config.toml.
#
# FIRECRAFT_WASM_LLVM: a folder with clang and llvm-ar, to use another one than what is found.
here=$(cd "$(dirname "$0")" && pwd)
tool=$1
shift

for dir in $FIRECRAFT_WASM_LLVM "" /opt/homebrew/opt/llvm/bin /usr/local/opt/llvm/bin; do
    for version in "" -22 -21 -20 -19 -18 -17 -16 -15 -14; do
        clang=${dir:+$dir/}clang$version
        ar=${dir:+$dir/}llvm-ar$version
        command -v "$clang" >/dev/null 2>&1 && command -v "$ar" >/dev/null 2>&1 || continue
        "$clang" --print-targets 2>/dev/null | grep -q wasm32 || continue
        case $tool in
        ar) exec "$ar" "$@" ;;
        # mvp: also for the build for older browsers. Nothing is lost by it here.
        cc) exec "$clang" --target=wasm32-unknown-unknown -mcpu=mvp -isystem "$here/include" "$@" ;;
        esac
    done
done
echo "No clang that can write WebAssembly was found (needed for WebP export and the PNG optimizer in the browser build)." >&2
echo "Debian and Ubuntu: sudo apt install clang llvm. macOS: brew install llvm." >&2
exit 1
