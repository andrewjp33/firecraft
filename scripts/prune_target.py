#!/usr/bin/env python3
"""Remove outdated FireCraft build outputs from target/ (cargo never does).

  scripts/prune_target.py [--dry-run] [DIR ...]      DIR: target/debug, target/<triple>/debug...

Each example and test program is linked with all of FireCraft and its debugging information (about
80 MB), and every set ever built stays: 42 GB filled a disk overnight. Once a newer app is built,
programs older than it are out of date (cargo would link them again before running them), so they
go. Of FireCraft's libraries and incremental data the newest few variants stay. The app, its
debugging information and the compiled dependencies are never touched.

Does nothing while cargo is using the directory.
"""

import re
import shutil
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Variants of one crate that are in use at once (library, its tests, clippy, features): up to 6.
KEEP = 8
HASHED = re.compile(r"^(?:lib)?(?P<name>.+)-(?P<hash>[0-9a-f]{16})(?:\..+)?$")
INCREMENTAL = re.compile(r"^(?P<name>.+)-[0-9a-z]+$")


def locked(folder):
    """Cargo's lock on this folder, or None while cargo is running in it."""
    try:
        import fcntl
    except ImportError:  # Windows: cargo refuses to lose files in use there.
        return open(folder / ".cargo-lock", "ab")
    f = open(folder / ".cargo-lock", "ab")
    try:
        fcntl.flock(f, fcntl.LOCK_EX | fcntl.LOCK_NB)
        return f
    except OSError:
        f.close()
        return None


def size(path):
    """Bytes freed by removing it (a file with another name elsewhere frees nothing yet)."""
    if path.is_dir() and not path.is_symlink():
        return sum(size(p) for p in path.iterdir())
    s = path.lstat()
    return s.st_blocks * 512 // max(s.st_nlink, 1) if hasattr(s, "st_blocks") else s.st_size


def outdated(folder):
    """The paths in a target/.../debug folder that can go."""
    app = next((p for p in (folder / "firecraft", folder / "firecraft.exe") if p.is_file()), None)
    built = app.stat().st_mtime if app else 0
    own = {p.name for p in (ROOT / "crates").iterdir()} | {"web"}
    own = {"firecraft"} | {"firecraft_" + n.replace("-", "_") for n in own}
    sources = [*ROOT.glob("crates/*/examples/*.rs")]
    examples = {p.stem for p in sources} | {p.stem.replace("-", "_") for p in sources}
    gone, hashes = [], set()

    # Example programs older than the app.
    for p in sorted((folder / "examples").glob("*")):
        if p.lstat().st_mtime < built:
            gone.append(p)
            if m := HASHED.match(p.name):
                hashes.add(m["hash"])

    # Libraries and test programs, by crate and variant.
    variants = {}
    for p in (folder / "deps").glob("*"):
        m = HASHED.match(p.name)
        if m and m["name"] in own:
            variants.setdefault(m["name"], {}).setdefault(m["hash"], []).append(p)
    for found in variants.values():
        newest = sorted(found, key=lambda h: max(p.lstat().st_mtime for p in found[h]), reverse=True)
        for i, h in enumerate(newest):
            program = [p for p in found[h] if p.suffix in ("", ".exe") and p.is_file()]
            # The app's own program has a second name outside deps.
            test = program and not (app and any(p.samefile(app) for p in program))
            if i >= KEEP or (test and all(p.lstat().st_mtime < built for p in program)):
                gone += found[h]
                hashes.add(h)

    groups = {}
    for p in (folder / "incremental").glob("*"):
        m = INCREMENTAL.match(p.name)
        if m and m["name"] in examples:
            if p.lstat().st_mtime < built:
                gone.append(p)
        elif m and m["name"] in own:
            groups.setdefault(m["name"], []).append(p)
    for found in groups.values():
        gone += sorted(found, key=lambda p: p.lstat().st_mtime, reverse=True)[KEEP:]

    # Cargo's notes on them, so it knows they need building.
    gone += [p for p in (folder / ".fingerprint").glob("firecraft*") if p.name.rsplit("-", 1)[-1] in hashes]
    return gone


def main():
    args = sys.argv[1:]
    dry = "--dry-run" in args
    folders = [Path(a) for a in args if not a.startswith("-")] or [
        p.parent for p in [*ROOT.glob("target/debug/deps"), *ROOT.glob("target/*/debug/deps")]
    ]
    freed = 0
    for folder in (f.resolve() for f in folders):
        if not folder.is_relative_to(ROOT / "target") or not (folder / "deps").is_dir():
            continue
        lock = locked(folder)
        if lock is None:
            print(f"{folder.relative_to(ROOT)}: cargo is running, not cleaned")
            continue
        with lock:
            gone = outdated(folder)
            freed += sum(size(p) for p in gone)
            for p in gone:
                if dry:
                    print(f"  would remove {p.relative_to(ROOT)}")
                elif p.is_dir() and not p.is_symlink():
                    shutil.rmtree(p)
                else:
                    p.unlink()
    if freed >= 50_000_000 or dry:
        print(f"{'Would free' if dry else 'Removed outdated build outputs:'} {freed / 1e9:.1f} GB")


if __name__ == "__main__":
    main()
