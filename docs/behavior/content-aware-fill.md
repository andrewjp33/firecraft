# Content-Aware Fill

FireCraft's own tool (asked for by the user, 2026-12-27); Fireworks has none. It shares the Paint
Bucket's slot, after the Gradient tool (G cycles through them), and changes a bitmap's pixels for
good, in one undo step. Code: `crates/raster/src/content_fill.rs` (the fill),
`crates/engine/src/content_fill.rs` (the tool).

## The tool

| Situation | A click |
|---|---|
| A pixel selection in a bitmap | Replaces the whole selection, wherever the click is. A soft selection mixes the result with what was there |
| No selection | Replaces the similar pixels connected to the clicked one (the Paint Bucket's Tolerance) and **Expand** pixels around them, for their soft edge |
| No bitmap there, or a selection on empty canvas | Changes nothing and says so |
| A selection of the whole bitmap | Changes nothing and says so: nothing is left to copy |

* **Sample within** (100 pixels at first): how far around the area it copies from, measured from the
  area's box. Lower it when something unwanted is copied, such as lettering next to the area.
* The selection stays, and every fill is another variation: click again for another try.
* A drag counts as a click where it began.
* Fully transparent pixels in the area: they are what is to be filled, so transparency is never
  copied. A selection reaching past the bitmap's edge therefore extends the picture. Without any
  in the area, transparency is part of the picture and is continued like a color (removing a
  spot from a transparent background leaves it transparent).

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

The result depends only on the pixels, the settings and the number of the fill, not on the number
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
* It works on one bitmap. Paths and texts have to be flattened first.
