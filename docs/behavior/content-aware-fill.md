# Content-Aware Fill and Content-Aware Brush

FireCraft's own tool (asked for by the user, 2026-12-27); Fireworks has none. It shares the Paint
Bucket's slot, after the Gradient tool (G cycles through them), and changes a bitmap's pixels for
good, in one undo step. Code: `crates/raster/src/content_fill.rs` (the fill),
`crates/engine/src/content_fill.rs` (the tool). The [brush](#the-brush) fills the same way.

## The tool

It takes the area as the Paint Bucket does (the user, 2026-12-27), and shares its Tolerance and Edge:

| Situation | A click |
|---|---|
| No selection | Replaces the similar pixels connected to the clicked one |
| A pixel selection, **Fill Selection** checked (at first it is; the tool has its own) | Replaces the whole selection, wherever the click is. A soft selection mixes the result with what was there |
| A pixel selection, Fill Selection unchecked | Replaces the similar pixels, up to the selection's edge. A click beside the selection changes nothing and says so |
| No bitmap there, or a selection on empty canvas | Changes nothing and says so; with Use Entire Document see below |
| Nothing left around the area | Changes nothing and says so |

* **Expand** (2 pixels at first) takes that many pixels around the similar ones too, for their soft edge.
* **Edge** softens outward from there: half strength on one more pixel for Anti-alias, a feathered
  rim for Feather. What was clicked is always replaced whole, or a ghost of it would stay.
* **Use Entire Document**, as the Rubber Stamp's: the similar pixels are looked for in the picture as
  it looks, and copied from it. The result goes into the bitmap being edited, selected or clicked;
  without one (a selection on empty canvas, a click on a path or text) into a new bitmap on the
  clicked object's or the current layer, so the objects below stay as they were. So does the result
  over a bitmap with Live Effects, opacity, a blending mode, a mask, or a group around it, which
  would change how it looks (a letter with effects, filled in place, stayed white).
* **Match Colors** (on at first) evens out the joins (step 4 below). Without it every pixel is an
  exact copy and no new colors appear, which matters for pictures with few colors (GIF, PNG 8).
* The selection stays, and every fill is another variation: click again for another try.
* A drag counts as a click where it began.
* Fully transparent pixels in the area: they are what is to be filled, so transparency is never
  copied. A selection reaching past the bitmap's edge therefore extends the picture. Without any
  in the area, transparency is part of the picture and is continued like a color (removing a
  spot from a transparent background leaves it transparent).

There is no setting for how far away it copies from (a first version had one, in pixels; the user
found it confusing). It looks up to 100 pixels around the area's box, or as far as the box's shorter
side is long, and twice as far again and again while there is less to copy than to fill. Copying
from the whole bitmap at once took as long but was worse: on `head.png` it brought in letters
from far away, on `tablet.png` a block of the wrong meadow.

**Alt and Shift give the Lasso** for as long as they're held (the user's request, 2026-12-27), to fill,
keep only what still needs touching up selected, and fill again: Alt+drag takes away from the
selection, Shift+drag adds to it (or starts one), both together keep what lies in both. They are the
Lasso's own keys, with its Edge setting and cursors, and the Tools panel shows it. The keys count when
the button goes down; they can be let go during the drag. A click with one held does nothing.

## The brush

The Content-Aware Brush (the user's idea, 2026-12-27) shares the Rubber Stamp's slot (S cycles through
them). It is dragged like the Rubber Stamp, but finds what to copy by itself. Code:
`crates/engine/src/content_brush.rs`, `crates/ui-egui/src/content_brush.rs`, and `GrowingFill` in the
raster crate.

* Everything brushed since the button went down is one area, shown with marching ants, and all of it
  can change again until the button is up. The fill always starts from the original pixels and never
  copies from the area: brushing along a scratch, the first steps may copy more scratch, which goes
  once that is brushed over too.
* **During the drag** only new pixels are filled, those that had copied from what has been brushed
  since, and those within 6 pixels of either (11 to 31% of the older ones per step of 8 pixels), so
  the rest of the picture stays still.
* **When the brush rests** (0.15 s) or the button goes up, the whole area is filled again at once,
  as Content-Aware Fill would: the drag had to choose its first pixels while most of the area was
  still unknown, and only ever saw thin slices of it. Of five strokes, tried with three seeds each, three came
  out clearly cleaner that way; one, over lettering, came out worse (see Limits).
  Without **Refine on Pause** (on at first; the user's request) this is left out, and what the drag showed stays;
  letting go then only fills what came since the last update.
* Letting go keeps the result in one undo step ("Content-Aware Brush"). Escape during the drag puts
  everything back. Every stroke is another variation; within a stroke it stays the same one.
* **Size** and **Edge** are the tip's, as the Rubber Stamp's (30 and 10% at first). Going over a
  pixel again adds nothing to a soft edge. **Use Entire Document** and **Match Colors** are shared with
  Content-Aware Fill and mean the same, with the same rules for a new bitmap.
* **P** pauses the stroke ([painting.md](painting.md#pausing-a-stroke)).
* A pixel selection limits the brush and stays as it is. Alt and Shift give the Lasso, as above.
* **Fill Transparent Pixels** (on at first, the user's choice): without it, transparent pixels brushed over stay as they
  are, so a cut-out keeps its edge, and a speck beside it becomes transparent. With it they are filled
  and transparency is never copied, also beside the bitmap up to the canvas's edge, as with
  Content-Aware Fill. (At first it depended on the pixel
  the stroke began on; nobody could see that, so the user had it replaced.)
* It changes the bitmap the Rubber Stamp would. Where nothing is drawn under the press and no bitmap is
  selected, that is the nearest one, so a stroke can begin beside a cut-out.

The filling runs on another thread, one job at a time, each with all that has come since the last.
Measured 2026-12-27 (debug build): 26 to 167 ms per update on average over a stroke, at most 41 to 439
ms, on pictures up to 1039 x 502. On 4000 x 3000 pixels with a 60 pixel tip the UI's own part was at
most 16 ms at a time, and letting go without a rest took 0.8 s. The browser version has no threads: jobs
run in between, each followed by a pause of one and a half times its length. It was not timed.

`crates/io/examples/content_brush_probe.rs` brushes along given points on any picture.

On a Bitmap symbol's instance both tools work in the symbol, at its resolution
([symbols.md](symbols.md#bitmap-symbols-firecraft-2026-12-30)).

## How it fills

1. The picture around the area is halved until the area is at most 3 pixels deep (at most 7 sizes,
   and never with fewer than 200 pixels to copy from).
2. At the smallest size every pixel, from the border inward, takes the source pixel whose
   surroundings are most like its own: the 32 nearest known pixels are compared. All sources are
   tried, or random ones when that would be over 3 million tries in a pass.
3. At each larger size a pixel starts from where the one it was part of came from. One pass goes
   ring by ring from the border inward, then a few passes over all of it. Tried are its current
   place, what continues the places its neighbors came from, and a few random ones.
4. Slight steps in color where copied parts meet (up to 24 levels) are spread over the pixels
   around. Larger ones are taken for real edges and kept, and parts that fit exactly stay exact copies.

The picture's own pixels count 3 times as much as filled ones; while going inward, those already
settled do too. Without that, a fine pattern such as 4-pixel stripes lost its step deep in the area,
because the smallest sizes blur it away.

The result depends only on the pixels, the settings, and the number of the fill, not on the number
of threads. Measured 2026-12-27 in the debug build (14 processors): 50,000 pixels 0.4 s, 700,000
pixels (1000 x 700) 1.5 s, or 2.6 s on one thread; 2 million 11 s on one thread. The browser version
has one thread; it was not timed.

`crates/io/examples/content_fill_probe.rs` runs it on any picture and times it.

## Sources

The design is FireCraft's, from published ideas. The source code of GIMP's Resynthesizer plug-in
(GPL), which the user remembered, was not looked at, nor any other program's.

* Best-fit re-synthesis (step 2): P. Harrison, *A Non-Hierarchical Procedure for Re-Synthesis of
  Complex Textures*, WSCG 2001, read for this. FireCraft doesn't use its order of filling by
  information; it goes inward and works from small to large instead.
* Continuing the places neighbors came from: M. Ashikhmin, *Synthesizing Natural Textures*, 2001.
* Small to large: L.-Y. Wei and M. Levoy, *Fast Texture Synthesis*, 2000.
* Spreading steps in color: P. Pérez, M. Gangnet, A. Blake, *Poisson Image Editing*, 2003.

PatchMatch (Barnes and others, 2009), the usual choice today, was avoided on purpose: Adobe holds
patents on it (US 8,285,055, 8,571,328, 8,811,749, 8,861,869). Keep its search, random steps in
shrinking windows around the current match, out of this code.

## Limits

* It copies single pixels in the same size and direction: it doesn't turn, scale or mirror what it
  copies, and knows nothing of what the picture shows. Large areas across several objects need
  several smaller fills.
* The same kind of thing right beside the area is likely to be copied into it: brushing out the word
  FINAL in "FINAL PROJECT" gave more Ps, as they fit the P next to it perfectly.
