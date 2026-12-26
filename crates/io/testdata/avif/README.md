Test files for reading AVIF, made for FireCraft with ImageMagick (`src.png`) and ffmpeg's libaom
encoder (2026-12-26):

| File | What it has |
| --- | --- |
| `src.png` | the picture the others show, 97 x 61 (odd sizes on purpose) |
| `420.avif` | 4:2:0, 8 bits, video range, BT.709 |
| `422_10.avif` | 4:2:2, 10 bits, video range, BT.601 |
| `420_12.avif` | 4:2:0, 12 bits, full range, BT.2020 matrix |
| `gbr.avif`, `gray.avif` | RGB and gray |
| `alpha.avif` | transparency, clear corners to an opaque center |
| `p3.avif` | the same numbers, said to be Display P3 colors |
| `anim.avif` | an image sequence: red, blue, green, 0.2 s each |
