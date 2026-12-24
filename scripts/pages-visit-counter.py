#!/usr/bin/env python3
"""Adds the visit counter (a GoatCounter pixel) to a built web page.

    pages-visit-counter.py dist/web/index.html

Only for the copy published at https://andrewjp33.github.io/firecraft/: the release workflow runs
this after packaging the web download, so the download and local builds never contact the counter
(package-release.sh refuses a web build that has it).
"""

import sys
from pathlib import Path

PIXEL = """  <!-- Visit counter (GoatCounter): counts a load of the page as a visit to the GitHub Pages site. -->
  <img src="https://andrewjp33.goatcounter.com/count?p=https%3A%2F%2Fandrewjp33.github.io%2Ffirecraft%2F" alt="" style="border:none;visibility:hidden;width:1px;height:1px;">
"""


def main() -> None:
    if len(sys.argv) != 2:
        sys.exit("usage: pages-visit-counter.py <built index.html>")
    page = Path(sys.argv[1])
    html = page.read_text(encoding="utf-8")
    if "goatcounter" in html:
        sys.exit(f"pages-visit-counter.py: {page} already has the counter")
    if html.count("</body>") != 1:
        sys.exit(f"pages-visit-counter.py: expected one </body> in {page}")
    page.write_text(html.replace("</body>", PIXEL + "</body>"), encoding="utf-8")


if __name__ == "__main__":
    main()
