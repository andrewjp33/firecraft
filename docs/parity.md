# Rendering parity

Every Fireworks PNG carries Fireworks' own flattened render (its `IDAT`), so FireCraft can be
scored against Fireworks on any real file without running Fireworks:

```sh
cargo run --release -p firecraft-io --example parity_report -- OUT_DIR files/*.png
make parity            # the same over ../ref_fw_images (REF_DIR=...)
```

`make parity` keeps every run in its own folder, `../parity_runs/<date>_<time>_<commit>/`
(`+changes` when there were uncommitted edits), next to the reference images. Open
`../parity_runs/index.html` to see all runs with their average match and the change from the
previous run; each run's `index.html` lists every file with its match, its change since the
previous run (green better, red worse), round-trip status and the comparison image (click to
enlarge, click a column title to sort). Each run folder also has `report.txt` (the printed
table) and `results.tsv`. The newest 10 runs keep their images (`PARITY_KEEP=N` to change);
older runs keep their tables. `PARITY_RUNS=dir` puts the runs elsewhere. The latest run is also
copied to `target/parity/` (replaced each run; `PARITY_OUT=dir` to change), its links pointing
back to the folder of all runs.

For each file it checks the lossless container round trip, opens and renders the document,
compares with Fireworks' render (match% = pixels within 8 levels, composited over white), checks
that a FireCraft save re-opens to the same render, and writes `OUT_DIR/<name>.cmp.png`
(Fireworks | FireCraft | difference).

## Interpolation of symbol instances

Fireworks draws scaled or turned symbol instances with its Preferences > Interpolation of the
moment and records none in the file, so a reference saved with Nearest Neighbor (mechscene2.png,
a Game Boy Advance animation) can't match a Bicubic render, Fireworks' default.
`interpolation.txt` in the reference folder lists the setting each checked file was saved with
(`<file><TAB>bicubic|bilinear|soft|nearest`, `#` comments with the evidence); the report renders
listed files with theirs and marks a non-Bicubic one in its notes, and unlisted files render
Bicubic. The list is measured, not remembered:

```sh
WINEPREFIX=~/.wine tools/fwmx-oracle/interp_sweep.sh OUT file.png...           # Fireworks MX files
CS6_PREFIX=~/Documents/work/CS6 tools/fwcs6-oracle/cs6_interp_sweep.sh OUT file.png...  # CS files
```

Each re-saves the files in Fireworks once per setting (`EditTransformMode` 1 Bicubic, 2 Bilinear,
3 Soft, 4 Nearest Neighbor; the preferences file is restored afterwards) and counts the pixels
that differ from each file's stored image, and those more than a few levels off (3% tolerance):
the setting with 0, or alone with 0 within the tolerance, is the one it was saved with; when all
give the same image, interpolation doesn't show in the file. On 2026-12-07: mechscene2.png
Nearest Neighbor, hd.png Bilinear (773 pixels 1-5 levels off, all in a skewed symbol: re-render
rounding; Bicubic up to 110 off; the user spotted it), six files Bicubic, the rest the same for
every setting, and the four Fireworks CS5 9-slice files the same for every setting in CS6 (which
reproduced CS5's images exactly). Every checked file is
listed, Bicubic ones too: for an unlisted file with transformed instances of bitmap symbols the
report also renders the other settings and notes "FITS ... BETTER" when one scores 2 points
more, so new references get checked (the score stays Bicubic's). A listed file isn't
second-guessed: mechscene2_loop2.png fits Nearest Neighbor 0.8 points better where FireCraft
draws it wrong in other ways, yet it was saved Bicubic.

## Reference set

The set started as 21 real documents (2007-2026; 20 Fireworks MX, 1 Fireworks CS3) and has grown
to 50 files: Fireworks CS5 test files (9-slice symbols, per-object locks), files saved by
FireCraft for compatibility checks (`*_fc*`), and a few plain PNG screenshots (`r1`-`r6`; the
report marks them "not a parity test").

Only a file whose stored image Fireworks drew is a parity test: the report reads the PNG's
`tEXt` "Software" entry (Fireworks writes "Macromedia Fireworks MX", "Adobe Fireworks CS5"...;
FireCraft writes none) and marks other files "SAVED BY FireCraft" or "SAVED BY Firepixel r2",
not a parity test: their stored image is that program's own render. They are still listed for the
round trip and save checks. A FireCraft save re-saved in Fireworks (`*_fc*_cs5`, to check that
Fireworks opens it right) has Fireworks' render again and counts. Since 2026-11-24, so earlier
runs' averages include FireCraft's own saves (95.9% then, 95.2% without them).

Themes.png (2002, a sample that came with Fireworks MX) has an empty stored image; until 2026-12-24 it
counted as a 33.7% match. The report now marks such files "STORED IMAGE IS EMPTY" and leaves them out.
Re-saved in MX (`probes/stale_refs/mx_Themes.png`, with Trebuchet MS found through a fontconfig file)
it matches 98.1%; the rest is on the round ends of its bevels. circles_hi_mask2.png and mechscene3.png
aren't stale: MX draws them again exactly as stored. circles_hi_mask2 is MX's double mask (95.1% with
that switched on for a test, [behavior/masks.md](behavior/masks.md)); mechscene3 isn't (no change). Its
black floor was a Glow of width 0 over soft shadows inside the symbol, which MX paints solid
([behavior/effects.md](behavior/effects.md)): 64.9 to 89.8%, and 97.4% with instances' bitmaps
scaled as MX does ([behavior/symbols.md](behavior/symbols.md)).

circles_hi_mask2.png shows MX's double mask, a bug CS6 fixed and FireCraft leaves out on purpose
([behavior/masks.md](behavior/masks.md)). Since 2026-12-27 the report lists it as "SHOWS A FIREWORKS MX
BUG" without counting it (56.4%), and the same file saved by CS6, circles_hi_mask2_cs6.png, counts
instead (95.4%: the masks match; CS6 leaves out the Glow on the "hi" mask, which MX and FireCraft draw).

As of 2026-12-31 (v0.7.0): 129 Fireworks-saved reference files average 99.5%: 89 match 100%, 25
more are above 99% and 15 are between 90% and 99%; all 198 files round-trip losslessly and re-open
to the same render after a FireCraft save. Of v0.6.1's files two score better, both with bitmaps in a
9-slice symbol, now sliced by the rules measured in CS6 (9slicesymbol_flat.png 90.6 to 99.0%, its CS5
re-save 90.6 to 99.1%), and none worse; the new file (pathGap_o.png) matches 100%. shapes_fc.png went from
98.9 to 94.9% by the same rules: it's a FireCraft save, scored against FireCraft's own older render, and
doesn't count.

As of 2026-12-27 (v0.6.1): 128 Fireworks-saved reference files average 99.3%: 88 match 100%, 23
more are above 99% and 17 are between 90% and 99%; all 187 files round-trip losslessly and re-open
to the same render after a FireCraft save. Of v0.6.0's files 19 that still count score better, mostly
from bevels, glows, and scaled and turned symbols drawn as MX draws them (mechscene3.png 64.9 to 97.4%,
head.png 81.9 to 100%, bolBadge.png 84.8 to 100%, mechscene2_loop2.png 89.7 to 99.96%, bolWNWide.png 82.1
to 91.6%), and one is 0.02 points lower (Animations.png, 99.90%). Two files no longer count: Themes.png
(its stored image is empty) and circles_hi_mask2.png, both above; without them v0.6.0's average would have
been 98.5%. Three more files are new, all above 99.9%.

As of 2026-12-22 (v0.6.0): 126 Fireworks-saved reference files average 97.6%: 82 match 100%, 19
more are above 99%, 17 are between 90% and 99% and 8 are below 90%; all 180 files round-trip
losslessly and re-open to the same render after a FireCraft save. Of v0.5.3's files three score
better, all much (9-slice symbols in Classic drawn as Fireworks CS draws them: 9slicesymbol.png
63.0 to 99.5%, 9slicesymbol_flat.png 72.9 to 90.6%, its CS5 re-save 72.9 to 90.6%) and none worse;
the five new files (three with pages, one with 500 layers, a CS6 Auto Shape) match 100%.

As of 2026-12-19 (v0.5.3): 121 Fireworks-saved reference files average 97.0%: 77 match 100%, 18
more are above 99%, 15 are between 90% and 99% and 11 are below 90%; all 166 files round-trip
losslessly and re-open to the same render after a FireCraft save. Of v0.5.2's files four score
better, three of them much (Brightness/Contrast: supermarket.png 87.0 to 100%, smoke.png 70.1 to
92.2%, Symbian_Series60.png 96.1 to 99.96%) and none worse.

As of 2026-12-18 (v0.5.2): 118 Fireworks-saved reference files average 96.7%: 74 match 100%, 17
more are above 99%, 15 are between 90% and 99% and 12 are below 90%; all 161 files round-trip
losslessly and re-open to the same render after a FireCraft save. Of v0.5.1's files two score
better (hd.png 98.0 to 99.2%, mechscene3 61.5 to 64.9%) and none worse.

As of 2026-12-11 (v0.5.1): the same 115 files and scores as v0.5.0; all 152 files round-trip and
re-open to the same render.

As of 2026-12-11 (v0.5.0): 115 Fireworks-saved reference files average 96.6%: 72 match 100%, 16
more are above 99%, 15 are between 90% and 99% and 12 are below 90%; all 150 files round-trip
losslessly and re-open to the same render after a FireCraft save. The 99 files of v0.4.1 went
from 95.4% to 96.2% (24 better, mostly the Eye Candy and Splat effects); three animated-symbol
scenes lost about 0.3 points (mechscene2_loop2, mechscene2_loop_resave, mechscene3), most likely
from instances now resampling as the Interpolation preference says.

As of 2026-12-04 (v0.4.1): 99 Fireworks-saved reference files average 95.4%: 47 match 100%, 9
more are above 99%, 33 are between 90% and 99% and 10 are below 90%; every file round-trips
losslessly and re-opens to the same render after a FireCraft save. The 97 files of v0.4.0 score
the same; the two added (bluesquares.png, bluesquares2.png, the copy and paste probes) match 100%.

As of 2026-11-27 (v0.4.0): 97 Fireworks-saved reference files (probes added since v0.3.0) average
95.3%: 45 match 100%, 9 more are above 99%, 33 are between 90% and 99% and 10 are below 90%;
every file round-trips losslessly and re-opens to the same render after a FireCraft save. On the
same files the average went from 95.2% (2026-11-24) to 95.3%, with path fills now anti-aliased as
Fireworks MX samples them.

As of 2026-11-19 (v0.3.0): 93 Fireworks-saved reference files (FireCraft's own `*_fc*` saves and
plain screenshots left out) average 96.0%: 41 match 100%, 9 more are above 99%, 34 are between
90% and 99% and 9 are below 90%; every file round-trips losslessly and re-opens to the same
render after a FireCraft save. One known difference is deliberate: Fireworks MX masks a single
bitmap with no effects twice (circles_hi_mask2.png), and FireCraft follows Fireworks CS6 there
([behavior/masks.md](behavior/masks.md)).

As of 2026-11-02: container round trip and FireCraft save/re-open are lossless for every file.
Render match on the original documents ranges from 34% (spectrum_wave) to 100%; most are above
80%. The feature use below is for the original 21 files (objects inside layers):

| Feature | Use | Files |
|---|---|---|
| Live effects | Hue/Saturation 105, Gaussian Blur 9, Color Fill 9, Convert to Alpha 9, Bevel 8, Glow 6, Drop Shadow 6, Curves 4, Brightness/Contrast 4, Inner Glow 4, Invert 3, Radial Blur 3, Motion Blur 2, Motion Trail 2, Levels/Auto Levels 2, Edges 1 | 15 |
| Gradient fills | Linear 35, Rectangular 33, Satin/Pinch/Ripple 2 each, Circular/Waves/Bars 1 | many |
| Blend modes (`BLDi`) | value 13: 106, 10/2/5: 1 each | 6 |
| Symbol instances (`ALSv`) | 119 | 4 |
| Animation | `tubes.png`: 103 frames | 1 |

Progress (match %): blend modes took tubes2 12 -> 56; gradient fills took cone to 100;
masks and hidden objects took cone3 0.5 -> 99, comicBorder 62 -> 99.7, 769_edit2 51 -> 100,
hd 37 -> 90, tablet 30 -> 90; live effects (measured Gaussian blur) took circles_hi 0.8 -> 30,
tubes2 56 -> 76, SOLAR 68 -> 76. Symbols took box 43 -> 99.8, tubes 23 -> 77.5, mechscene2 42 -> 65, bolWNWide 0 -> 34.

Current (2026-11-02): 769_edit2 100, box 99.8, comicBorder 99.7, cone3 99, tablet 97.9,
hd 94.6, gym 94.2, tubes 91.1, tubes2 89.0, tm 87.1, circles_hi 82.6, bolWNWide 80.7, sun 80.4,
SOLAR 75.7, eye 74.3, mechscene2 68.0, ball 66.5, spectrum_wave 33.6.
Remaining gaps: text (FireCraft still shows Fireworks' cached text images), bevels with
softness, decorative gradients, stroke rendering (1-px strokes), and parts of the Eye Candy
plug-ins.

Fixed thanks to this set: objects within a layer are stored **top first** (`ELMv`), the reverse of
drawing order.
