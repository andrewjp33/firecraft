#!/usr/bin/env python3
"""Fetch the free fonts the web version offers for download, into target/web-fonts.

Browsers without access to the computer's fonts have no Japanese, Korean or Chinese for documents.
FireCraft offers Noto Sans JP, KR and SC then, from its own site (see `download_font` in
src/main.rs). The fonts aren't kept in the repository (38 MB): this gets one exact version of each,
checks it and compresses it. `make web` and `make web-debug` run it; post_build.py puts the files in
the site's fonts/ folder. Files already there and right aren't fetched again.
"""

import gzip
import hashlib
import sys
import urllib.request
from pathlib import Path

REVISION = "66a36c8c94b1a5d992ee4e7f392fccfe4945767c"
BASE = f"https://raw.githubusercontent.com/google/fonts/{REVISION}/ofl/"
# (file on the site, its source, the source's SHA-256, whether to compress it)
FILES = [
    ("NotoSansJP.ttf.gz", "notosansjp/NotoSansJP%5Bwght%5D.ttf",
     "c2f3b4d463500a2ddcd3849cded1fceeb9fd6d1c32e6cbecd568453ba50fc68f", True),
    ("NotoSansKR.ttf.gz", "notosanskr/NotoSansKR%5Bwght%5D.ttf",
     "194018e6b2b293a7964f037b25c0249ce1418bc9ab3c971060a03aa57861e252", True),
    ("NotoSansSC.ttf.gz", "notosanssc/NotoSansSC%5Bwght%5D.ttf",
     "a3041811a78c361b1de50f953c805e0244951c21c5bd412f7232ef0d899af0da", True),
    # (the same text for all three)
    ("NotoSans-OFL.txt", "notosansjp/OFL.txt",
     "1c05c68c34f9708415aada51f17e1b0092d2cea709bf4a94cd38114f9e73d7d9", False),
]


def right(path: Path, digest: str, compressed: bool) -> bool:
    try:
        data = path.read_bytes()
        return hashlib.sha256(gzip.decompress(data) if compressed else data).hexdigest() == digest
    except (OSError, EOFError, gzip.BadGzipFile):
        return False


def main() -> None:
    out = Path(__file__).resolve().parent / "../../target/web-fonts"
    out.mkdir(parents=True, exist_ok=True)
    for old in out.iterdir():
        if old.name not in [name for name, *_ in FILES]:
            old.unlink()
    for name, source, digest, compress in FILES:
        if right(out / name, digest, compress):
            continue
        with urllib.request.urlopen(BASE + source, timeout=120) as answer:
            data = answer.read()
        if hashlib.sha256(data).hexdigest() != digest:
            sys.exit(f"fetch_fonts.py: {source} isn't the expected file")
        # (mtime 0: the same bytes on every build)
        (out / name).write_bytes(gzip.compress(data, 9, mtime=0) if compress else data)
        print(f"fetch_fonts.py: {name}")


if __name__ == "__main__":
    main()
