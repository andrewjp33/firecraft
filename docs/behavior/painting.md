# Painting tools

Brush, Pencil, Eraser, Rubber Stamp (`crates/engine/src/stamp.rs`) and Paint Bucket
(`crates/engine/src/paint.rs`), measured against Fireworks
MX by performing the gestures in the real program (under Wine, `tools/fwmx-oracle/xin.py`) and
replaying them with `crates/engine/examples/paint_probe.rs`.

## Which bitmap a stroke paints on

| Situation when the mouse is pressed | Result in Fireworks MX |
|---|---|
| A bitmap is selected | The stroke goes into it, wherever it starts |
| Nothing selected, press on a bitmap's pixels | The stroke goes into that bitmap |
| Nothing selected, press on empty canvas | A new bitmap on the current layer, left selected |
| A marquee drawn on empty canvas with no bitmap being edited | A new bitmap on the current layer, only inside the marquee ([selection.md](selection.md)) |

In FireCraft a press on an instance of a Bitmap symbol paints on, or fills, the symbol
([symbols.md](symbols.md#bitmap-symbols-firecraft-2026-12-30)).

So a second stroke elsewhere continues the bitmap the first one made. The Eraser works on the
selected bitmap or the one under the press and never makes one. A pixel selection confines all
of them. Fireworks shows no selection box while a painting tool is active.

Fireworks trims a bitmap to its opaque area when bitmap editing ends ("Exit Bitmap Mode"), after
any bitmap tool: a Brush or Eraser stroke inside a 200 x 150 bitmap whose pixels cover 10,10
170x120 left it 10,10 170x120, margins it had before included (measured 2026-11-15). FireCraft
has no bitmap mode to leave, so it trims at the end of every stroke, fill and delete; see
[selection.md](selection.md#deleting-selected-pixels) for Exit Bitmap Mode itself. Undo step names
follow Fireworks MX: "Brush Tool", "Eraser Tool", "Rubber Stamp Tool", "Pencil Tool" (by analogy, not measured),
"Fill" (Paint Bucket).

## Empty bitmaps

The Layers panel's **New Bitmap Image** button (between New/Duplicate Layer and Delete; Add Mask
sits beside it in Fireworks MX) and **Edit > Insert > Empty Bitmap** add an empty bitmap to paint,
fill or draw a marquee in. Measured in Fireworks MX under Wine on a 120 x 80 canvas (2026-11-15,
menu driven with `xin.py`, document read back with a `.jsf`):

| Step | Fireworks MX |
|---|---|
| Insert > Empty Bitmap | An image at 0,0, 120x80 (the canvas), transparent, at the top of the current layer, selected; no selection box; the title shows "(Bitmap)"; **no undo step** |
| Leave it (the bitmap-mode stop button, or select something else) still empty | It is removed, again with no undo step |
| Brush stroke into it | Still 0,0 120x80 while editing it |
| Leave it after the stroke | Trimmed to the painted pixels (17,10 63x43), as the undo step "Exit Bitmap Mode" |

The scripting call `dom.addNewImage(rect, fill)` is something else: an image of that size that
stays when deselected. `addNewImage()` without a rectangle fails.

FireCraft (`DocState::insert_empty_bitmap`): the same canvas-sized, selected, unrecorded bitmap,
with no selection box. It counts as empty while its pixels are untouched (its image stamp is the
one it was made with), and is removed without an undo step when it is neither selected nor
holding the pixel selection. A stroke into it trims it at the end of the stroke, and a Paint
Bucket fill (the whole bitmap counts, or the marquee drawn in it) trims it after the fill, so
FireCraft has no separate bitmap mode to leave. A press on the canvas with the Pointer does not
drag it.

## Strokes

* A stroke runs through the **middle of the pixels under the mouse** (`floor + 0.5`), for the
  Brush and for the Pencil, anti-aliased or not.
* Same brush engine as path strokes ([strokes.md](strokes.md)).
* The Pencil is the "1-Pixel" preset, or "1-Pixel Anti-Aliased" with Anti-Aliased on (off by
  default). Auto Erase draws in the fill colour when pressed on a pixel of the stroke colour.

## Eraser

Defaults from the preferences file: size 13, round, Edge 2 (`EraserToolSoftEdge` is in tenths: 20),
opacity 100%.

* **The tip is Fireworks' own brush tip** (`tip_value`, [strokes.md](strokes.md)): round with the
  bell curve, square with a linear ramp; the Edge is its softness. Single dabs of sizes 7 to 60 at
  Edge 2 to 100 match Fireworks MX to within one level.
* A round tip has `size + 1` cells per side (the extra one on the far side), a square one `size`.
  Odd sizes centre on the mouse's pixel; even round ones on its left/top edge, even square ones
  on its right/bottom edge.
* One dab per pixel along the stroke; each removes its cover from what's left; the opacity
  applies once to the whole stroke, so overlapping dabs never exceed it.

## Rubber Stamp

Measured in Fireworks MX under Wine on 2026-12-26: gestures made with the real tool, replayed with
`crates/engine/examples/stamp_probe.rs`. Defaults from the preferences file: size 16, Edge 50
(`StampToolEdge` 500), spacing 20%, Source Aligned on, Use Entire Document off.

**The source**

* With no source yet, a click picks it (and paints nothing). Later, Alt+click picks another.
* With nothing selected, picking makes the bitmap there the one worked on: strokes read it and
  paint on it wherever they are pressed, over another bitmap too.
* The first stroke lays the picked pixel under the press. With **Source Aligned** the distance
  stays the same for the following strokes; without it, each stroke starts from the picked pixel
  again. After strokes without it, the first aligned one starts from the picked pixel too.
* The source belongs to the tool, not to a document: it carries over to another one.
* It is read **as it was before the stroke**, so a stroke over its own source doesn't smear.
  Beyond the bitmap there is nothing to copy. A marquee confines the painting, not the source.
* **Use Entire Document** copies from the picture as it looks: all visible objects and the canvas
  color. Otherwise only from the bitmap painted on.

**The stroke**

* Each dab is the Eraser's round tip, to the pixel (sizes 1 to 100, Edge 0 to 100: identical).
* Dabs are `size x 20% x Edge` apart, at least 1 pixel: 1.6 at size 16 and Edge 50, 5 at 25 and
  100, always 1 at Edge 0. There's no extra dab where the stroke ends.
* A line between two mouse positions is walked pixel by pixel along its longer side, the other
  coordinate rounded (halves away from zero). The first pixel at or past the next multiple of the
  spacing gets a dab; what's over carries on, into the next line too.
* The dabs build up one cover, rounded to a byte dab by dab. The copied pixels are laid down
  through it once, with their own transparency, the opacity (127 of 255 at 50%: cut, not rounded)
  and the blend mode. So opacity isn't exceeded where dabs overlap, but a second stroke adds to it.
* Painting past the bitmap's edge makes it bigger.
* Shift does nothing (the Eraser, in the same test, kept to a straight line).
* The undo step is "Rubber Stamp Tool".

**On the canvas**: the tip's outline at the pointer, and at the pixel copied there an open cross in
the same blue: arms 7 screen pixels long, 1 away from the middle pixel, the same at any size of tip.
Before the first stroke after a pick it waits on the picked pixel. While a click would pick the
source (none yet, or Alt held) the pointer is a small ringed target and neither shows.

**Compared**: 12 probes, about 70 strokes: slow and fast, straight, slanted and bent, ten tip
sizes, transparent and half-transparent sources and targets, a marquee, unaligned, Use Entire
Document. Ten match in every pixel. Partial opacity differs by one level in 2 pixels, and Multiply
at 70% with a half-transparent source by one level in 68.

Not measured: whether Fireworks MX remembers the opacity and blend mode separately for each tool.
FireCraft shares them between the Brush, Pencil, Rubber Stamp and Paint Bucket.

## The tip on the canvas

Over the canvas the Brush, Eraser and Rubber Stamp hide the pointer and show their tip: a 1 px outline in the
selection blue (#00A8FF), round (a square Eraser: square), centred on the pointer, its size on
screen rounded up to an even number of pixels (Fireworks MX, measured 2026-11-26: a 13 px tip drew
14, 5 drew 6, 3 drew 4, 1 drew 2, 40 drew 40; at 200% 13 drew 26). While the outline is 4 pixels or
less a small open cross shows as well (2 at 200% did, 3 at 200% didn't); in FireCraft also when the outline is
all around the view, so that the pointer isn't lost. FireCraft's circle takes
the pixels within `half - 0.15` of the centre, matching those circles exactly up to 14 pixels (the
40-pixel one differs in 16 of its 112 pixels). The Pencil keeps a pencil cursor, no outline.

## Size and Edge keys

FireCraft's own, after Photoshop's (the user's request, 2026-12-30; `crates/ui-egui/src/tip_keys.rs`):
with the Brush, Eraser, Rubber Stamp, Content-Aware Brush and Selection Brush, `[` makes the tip smaller and `]` larger,
and Shift+`[` lowers and Shift+`]` raises its Edge. Held, they repeat; while a stroke is being drawn they do
nothing, but a paused one goes on with the new tip.

* Sizes go to the next multiple of a step that grows with the tip: 1 up to 10, 5 up to 50, 10 up to
  100, 25 up to 200, 50 up to 300, then 100, to the Property inspector's maximum. So 13 goes to 15 or 10,
  and going up and down again passes the same sizes.
* The Edge goes from 0 to 100% by the same steps (Photoshop's by quarters; the user wanted it finer). It is
  a softness, so Shift+`]` makes the tip softer; Photoshop's keys change the hardness, where Shift+`]`
  makes it harder. The user prefers it this way round.
* **Alt+right-drag** on the canvas changes the size finely, right for larger and left for smaller (after
  Photoshop's; the user's request, 2026-12-30): by 1 for each screen pixel up to 200, from there on by half a percent,
  so that 1 to 1000 takes about 520 pixels, at every zoom. (At first it went by canvas pixels: zoomed in, the
  screen ended before the size did.) The tip shows where the drag began, with the small open cross in its
  middle; the pointer is hidden until the button is let go (the user's choice, over the size as a number in the tip
  or the cross as the pointer). Alt can be let go once it has begun,
  and Alt+right-click opens no context menu with these tools. Many Linux window managers (MATE's among them) keep Alt+drag for
  moving and resizing windows: Ctrl+Alt+right-drag does the same.
* On keyboards without the brackets there (German, French...), the two keys right of P do the same.

## Pausing a stroke

P while drawing with the Brush, Pencil, Eraser, Rubber Stamp, Content-Aware Brush or Selection Brush pauses the stroke
(FirePixel's extension, asked for here on 2026-12-30; Fireworks has none). The button can then be let go,
the pointer moves freely, and the view can be zoomed and scrolled. The next press on the canvas goes on with
the **same** stroke from there, not joined to where it was paused, so a half-transparent stroke gets no
darker where its parts cross. With the button still down, P again goes on where the pointer is. A message
says how to go on while a stroke is paused. With no stroke under way P is the Pen's key as ever.
Code: `DocState::pause_stroke`, `resume_stroke` and `finish_stroke` (`crates/engine/src/paint.rs`).

* **Letting go** after going on ends the stroke as always, unless it is paused again first.
* **Enter** and **Escape** finish a paused stroke, and so does going on to something else: another tool,
  document or frame, saving, exporting, copying, or any command that changes the document (it comes
  after the stroke in the History). However often it was paused, it is one undo step.
* **Undo** gives a paused stroke up, Redo finishes it. While the button is down both do nothing
  (Fireworks MX, as FirePixel measured).
* **Settings changed while it is paused** count from there on. Size and Edge leave it the same ink, so
  crossings are still painted once; with another color, opacity, blend mode, brush or texture the new
  part goes over the ones before.
* A **Shift** line starts where the part being drawn began, and leaves the parts before it.
* The **Rubber Stamp** keeps its distance to the source, also without Source Aligned, and copies the picture
  from before the stroke. Alt+click for another source finishes a paused stroke first.
* The **Content-Aware Brush** goes on filling while it is paused. What it copies from, Match Colors and Fill
  Transparent Pixels stay as they were when the stroke began.
* The **Selection Brush** has its undo step from the first pause on ([selection.md](selection.md#selection-brush)).
* FirePixel's subtracting with Alt, and pausing only for as long as P is held, aren't here.

## Paint Bucket

Defaults: tolerance 32, Anti-alias edge. It selects like the Magic Wand in its Classic style
([magic-wand.md](magic-wand.md)) and paints the tools' fill through that mask. Clicking a path
fills the path. Nothing outside the bitmap's opaque area is filled.

The fill is the whole of the tools' fill, as in Fireworks MX: its color, gradient, pattern or Web
Dither, and texture. A gradient or pattern is placed on what it fills as on a new object of that
size: a clicked path gets the tools' fill with default handles for its bounds, and pixels get it
across the box of the pixels filled (the texture tiled from that box's corner). Dragged with a
gradient fill, the gradient runs from where the drag began to where it ended, as the Gradient
tool's (Shift: in steps of 45 degrees); the fill goes where the drag began. Not measured
against MX yet: where MX places a bucket gradient on pixels.

**Alpha counts as a colour channel in the distance** (the Magic Wand's too), measured on an
eraser's soft edge with a green seed at tolerance 32:

| Pixel | d | Mask = 255 + tolerance - d | Result |
|---|---|---|---|
| alpha 223 | 32 | inside the region | filled completely |
| alpha 49 (next to the region) | 206 | 81 | alpha 114 |
| alpha 0 (not next to the region) | 255 | not in the 1-px ring | stays transparent |
| black line | 180 | 107 | 42% fill colour |

The same rule held for the wand at tolerance 102 (alpha 114 at distance 156: mask 201).

## Live strokes

Each update stamps only the new dabs into the stroke's kept ink (`LiveInk`; the Eraser keeps what
is left of each pixel), so the time per update doesn't depend on the stroke's length. A test
compares this with drawing the whole stroke at once, for every preset. `examples/paint_bench` and
`examples/paint_long` measure it.

## Results

Same gestures, flattened result compared with Fireworks MX's:

| Tool | Result |
|---|---|
| Pencil (3 strokes), Brush (1-Pixel Anti-Aliased, diagonal) | identical |
| Eraser, size 13 | identical along the stroke; 93 pixels differ at the rounded ends, at most 34 levels |
| Paint Bucket around that erased shape | 127 more pixels differ, on its soft outline, about 2 levels |

## Picking colors

Measured in Fireworks MX on 2026-12-27 (a picture of four plain colors):

* **Alt with the Paint Bucket or Gradient tool** gives the Eyedropper for as long as it's held: its
  cursor, and a click makes the color under it the fill color. The Gradient tool keeps its gradient;
  the Tools panel's fill box shows the picked color. (The Rectangle tool's Alt draws from the center.)
* **Alt with the Brush, Pencil or Line tool** picks the stroke color. Really Fireworks MX picks into
  whichever color box is active, and choosing the Brush or Pencil makes that the stroke's; the Line
  tool leaves it, so after a rectangle was filled its Alt picked a fill color. FireCraft has no active
  color box: the Line always picks the color it draws in, and the Eyedropper tool itself the fill's.
* **The cursor** has a small square right of its tip for the fill color, a small wave for the stroke
  color.
* **A drag** picks the color where it is let go. The Eyedropper tool itself does the same.
* **A selected path** takes the color as its fill, with all of them; a selected bitmap stays as it is.
  A path with a gradient fill keeps the gradient, with the color under it. FireCraft's Line gives a
  selected path its stroke color; its Brush and Pencil leave paths alone (choosing them in Fireworks
  MX deselects paths).

FireCraft does the same: `alt_shift_tool` in canvas.rs, `ToolOptions::pick_fill`. The color shows in
the fill box during the drag, and a selected path or text takes it at the end, as one undo step. With
nothing selected and a gradient or pattern in the fill box, the fill becomes a plain color, so the
Paint Bucket pours what was picked (not measured in MX with nothing selected). As with Ctrl's Pointer,
what is held when the button goes down counts until it comes up. Holding Alt and dragging moves
windows in many Linux desktops, before FireCraft sees it.
