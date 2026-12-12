# Convert Marquee to Path and Convert Path to Marquee (Fireworks CS6)

These commands are not in Fireworks MX; Fireworks CS added them. They were measured in Fireworks
CS6 under Wine on 2026-12-11, partly through the UI (`tools/fwcs6-oracle/cs6_launch.sh` on a private
Xvfb with marco) and partly by script (`cs6_run_jsf.sh`). The script API is
`dom.convertPathToMarquee(mode, featherAmount)`, `dom.convertMarqueeToPath()`, and
`dom.getPixelMask()` / `dom.setSelectionMask(mask, "replace")` to read and set a marquee as
`{maskKind: "zlib compressed", maskData: <hex>, maskBounds, ...}` (8 bits per pixel).
`setSelectionMask` only works while a bitmap is selected (`dom.addNewImage(rect, true)` first).
FireCraft code: `crates/engine/src/marquee_path.rs`, `crates/raster/src/trace.rs`.

## Menus

| Command | CS6 menu | Shortcut | Undo step |
|---|---|---|---|
| Convert Marquee to Path | Select, after Smooth Marquee... (with a separator) | none | Convert Marquee to Path |
| Convert Path to Marquee... | Modify, after Align, before Combine Paths | none | Convert Path to Marquee |

FireCraft puts them in the same places in the menu bar. The canvas context menus keep Fireworks
MX's items. FireCraft's Convert Marquee to Path has a dialog ("Convert Marquee to Path...", see
below). Enter accepts both dialogs and Escape cancels them.

## Convert Path to Marquee...

* A dialog: **Edge** (Hard, Anti-alias, Feather) and an amount, enabled for Feather (10 when
  Feather is picked). CS6 keeps the choice in `ConvertMarqueeMode` and `ConvertMarqueeAmount`;
  FireCraft keeps it as `path_marquee_edge` with the other tool settings. The default is Anti-alias.
* The **selected paths** turn into the marquee and are **deleted**. Several paths, or a group, give
  the union of their fills. **Strokes don't count**: an ellipse with a 13 px stroke gives just its
  fill. Text does nothing. Paths that are not selected stay.
* The pixels: **Anti-alias** is CS6's AGM fill renderer. Every 4 x 4 sub-cell the fill touches
  counts 16, capped at 255 (`coverage_agm`, even-odd per path). It matched all 300 pixels of an
  ellipse (10.5, 10.25)-(30, 25). **Hard** is that mask above 191 (all 285 pixels matched). This
  differs from how Fireworks MX's Lasso and fills rasterize.
* **Feather**: CS6's Feather 10 on a 160 x 120 ellipse reaches 9-10 px past the path.
  FireCraft uses its marquee feather (three box blurs), which is up to 15 levels off over that
  edge and reaches about a pixel further. Matching Fireworks' feather is still open (as for
  the other selection tools; see [selection.md](selection.md)).
* CS6 gives the marquee to the bitmap under it, when there is one. With no bitmap, it makes an
  empty bitmap for the marquee. **FireCraft always makes a new empty bitmap** (the user's choice,
  2026-12-11), on top of the current layer and the size of the canvas. As after Insert > Empty
  Bitmap, the bitmap goes away again if nothing is put into it: Escape (Exit Bitmap Mode), picking
  another layer or object, or the Pointer's exit all remove it. Paint or fill into the marquee and
  the bitmap stays.
* The tool: with Scale, Skew, Distort or 9-slice Scaling out, CS6 switches to the Pointer as soon
  as the dialog opens (before OK). With the Subselection tool, it keeps that tool. FireCraft does
  the same. The marquee shows its ants with every tool.
* An open line selects nothing. FireCraft then does nothing; CS6 still deletes the line.

## Convert Marquee to Path

* One new path, named "Path" and selected, with the **current fill and stroke** (the Tools panel's
  colours and the Property inspector's fill and stroke). It goes **on top of the current layer**.
  The marquee ends; the bitmap stays (CS6 drops the empty bitmap it made for a marquee on empty
  canvas). Islands and holes are contours of the one path.
* **Threshold**: a pixel counts when at least half selected (128 in, 127 out). A feathered
  ellipse comes back about the size of the ellipse.
* **CS6's outline is crude.** Its nodes sit on the centres of the edge pixels, so the path lies
  half a pixel inside the selection. It puts a node where the outline turns: a circle of radius
  14 gets 4 nodes, a 25-pixel star 15 rough ones, a rectangle its 4 corners at pixel centres. A
  single selected pixel gives a path with no points. (FirePixel's version keeps a node at every
  pixel step and only merges straight runs.)
* **FireCraft traces instead** (`firecraft_raster::trace`):
  1. It follows the 50% level by marching squares over the pixel centres. That puts hard masks on
     their pixel edges and anti-aliased ones on the true edge, to a fraction of a pixel.
  2. It drops islands and holes under 2 square pixels (wand specks).
  3. It finds corners (a turn of over 60° within 2 px) and moves a corner between two straight
     runs to where they meet, so rectangles get exact corners.
  4. Between corners, a hard mask's outline is reduced to the middles of its runs of stair
     steps. A step lies up to half a pixel off the edge it stands for; the middles lie on that
     edge, whatever its slope. (Smoothing alone left a node at every step of a nearly flat
     edge.) Optional smoothing comes next.
  5. It fits cubic Béziers within the tolerance (0.5 px), each turning at most 100°, so a circle
     gets 4 points as Fireworks' ellipses do. A nearly straight cubic becomes a line.

  FireCraft's dialog sets these, with the path previewed on the canvas as the options change
  (drawn as the Subselection tool shows paths) and a count of its points. The outline is traced
  once when the dialog opens; each change only refits it.

  | Option | Default | Range | Effect |
  |---|---|---|---|
  | Tolerance | 0.5 px | 0.05-50 px | How far the curves may stray from the outline; less gives more points |
  | Corner angle | 60° | 1-180° | Turns sharper than this within 2 px become corners; 180° gives none |
  | Smoothing | 0 | 0-100 | Smooths the outline before the fit (a third of this many rounds); rounds off noisy edges, and corners and tips with them |
  | Ignore specks under | 2 px² | 0-100,000 px² | Islands and holes with less area are left out |

  Tolerance and Smoothing use logarithmic sliders, so small values stay easy to set.

  OK keeps the options for next time (`trace_*` among the tool settings). Defaults restores them.

  Results: a 20 x 12 marquee gives 4 corner nodes on the pixel edges, with no handles. A circle
  of radius 20 gives 4 smooth nodes within 0.03 px of the true circle. A wavy 120 px blob with a
  notch and a hole gives 26. The same blob at 4000 x 4000 gives 96 nodes in about 90 ms (release
  build).
* Round trip: Convert Marquee to Path then Convert Path to Marquee (Anti-alias) changes only
  pixels the outline crosses. Hard needs three quarters of a pixel, so the stair steps of a hard
  marquee can lose edge pixels that way.

## Marching ants on large marquees

FireCraft draws marching ants by walking every pixel edge of the mask each frame. Above 4 million
pixels it used to draw only the bounding box. Now it draws the ants along the traced outline
(`Outline`, cached until the document changes), as black dashes on white that move.
