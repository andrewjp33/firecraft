# Pixel selections (marquee, Lasso, Magic Wand)

Measured in Fireworks MX under Wine on 2026-11-15. Document: 200 x 150 canvas, a red bitmap at
10,10 100x80 on Layer 1 and a blue one at 80,50 100x80 on Layer 2. The marquee ran from 60,30 to
140,110. MX's docked panels (Layers, History, Property inspector) sit right of and below its
default 1024 x 740 window; on a bare Xvfb they only show once the main window is made bigger
(`xin.py move 500 300 resize 1280 1000`). Step names were read from the Edit menu's Undo item.

| Action (marquee active) | Fireworks MX | Undo step |
|---|---|---|
| Draw a marquee on red | Red is edited (pencil in its Layers row), Layer 1 is current | Select Pixels |
| Click blue's row in the Layers panel | The marquee stays where it is and now applies to blue; the pencil moves to blue's row | Edit Bitmap |
| Edit > Clear | Only blue's pixels inside the marquee go; the marquee stays | Delete |
| Click red's row | Same marquee, now on red | Edit Bitmap |
| Undo "Edit Bitmap" | Back to editing blue, marquee unchanged | |
| Undo "Delete" | Blue's pixels come back, marquee unchanged | |
| Click a layer's name row | The marquee ends | Layer Change |
| Select > Deselect | The marquee ends | Deselect |
| Select > Select All | | Select All |
| Choose the Pointer tool, or press Escape | Bitmap editing ends and the marquee with it | Exit Bitmap Mode |
| Choose a vector or web tool (Line, Pen, Rectangle, Ellipse, Text, Freeform, Hotspot, Slice) | Bitmap editing and the marquee end, and nothing stays selected | Exit Bitmap Mode |

So a selection belongs to the canvas, not to a bitmap: the same marquee can clear or fill one
bitmap after another.

## Bitmap mode and the Exit Bitmap Mode button

Fireworks MX (2026-11-15): a Pointer double-click on a bitmap enters bitmap mode with the
Marquee tool chosen (undo step "Edit Bitmap"; no selection box; the document footer's round stop
button turns red). Drawing a marquee and pressing Delete removes pixels ("Delete"); the stop
button ends bitmap mode ("Exit Bitmap Mode"): the bitmap stays selected with its handles, trimmed
to what's left, and the tool stays the Marquee. A double-click with the Marquee tool doesn't
enter bitmap mode.

FireCraft: the same double-click (`DocState::enter_bitmap_mode`, kept in undo history as
`bitmap_edit`; it ends when the bitmap is no longer selected); `in_bitmap_mode` is true with a
pixel selection, a double-clicked bitmap still selected, or an untouched empty bitmap. The
footer's stop button, after Next frame as in Fireworks MX, is red then and runs
`exit_bitmap_mode`, as the Pointer tool and Escape do.

Choosing a tool, Fireworks MX (2026-12-06, the History panel open; a bitmap double-clicked, or
also a marquee drawn, then the tool chosen by its button or its key, U for the Rectangle): the
**Pointer** ends bitmap mode keeping the bitmap selected; the **vector and web tools** (Line,
Pen, Rectangle, Ellipse, Text, Freeform, Hotspot, Slice) end it leaving **nothing selected**;
both record "Exit Bitmap Mode", with or without a marquee. The selection, bitmap and view tools
keep bitmap mode (Subselection, Select Behind, Scale, Crop without a marquee, the marquee and
lasso tools, Magic Wand, Brush, Pencil, Eraser, Blur, Rubber Stamp, Eyedropper, Paint Bucket,
Gradient, Hand, Zoom). The Knife can't be chosen then (it needs a selected path). FireCraft does
the same (`exit_bitmap_mode_deselecting` for the vector and web tools). Read step names from the
History panel: the Edit menu's Undo label under Wine showed "Edit Bitmap" after such an exit.

Picking another bitmap in the Layers panel
while editing moves the editing there ("Edit Bitmap").

## Marquee shape, dragging and clicking

Measured in Fireworks MX on 2026-11-15 (empty 200 x 150 document, Marquee with Anti-Alias, the
default):

* **Rectangles are whole pixels with hard edges.** A drag from the pixel at canvas 20,20 to the one
  at 60,50 selects pixels 20 to 59 by 20 to 49; filled with the Paint Bucket, the saved file has
  only alpha 0 and 255. A second marquee overlapping the first, filled the same way, leaves no
  seam. Anti-Alias only smooths an oval's outline. (FireCraft used to put the edges where the
  pointer was, on half pixels, and soften them; a second fill then flooded through that soft
  edge and left a lighter seam.)
* **Dragging inside the selection moves it**, with the Marquee tool or the Magic Wand: the
  outline moves, the pixels stay ("Move").
* **Tool cursors** elsewhere on the canvas (Fireworks MX, 2026-11-26): the Marquee and Oval
  Marquee show a thin 1 px cross, the Magic Wand a wand running down to the right from a small
  sparkle at its tip, the hotspot. FireCraft draws lookalikes from shapes.
* **Shift, Alt, Shift+Alt** add a mark below right of the marquee tools' cross, and below the
  Magic Wand's sparkle: **+** (add to the selection), **−** (subtract), **×** (intersect). Over
  the selection the marked cursor shows too, not the move cursor (a drag there draws, it
  doesn't move). Seen in Fireworks MX 2026-11-26; FireCraft's marks are its own drawings. With
  nothing selected no mark shows, for the Marquee, Lasso and Magic Wand alike (2026-12-26).
* **Shift and Alt have two jobs with the Marquee and Oval Marquee** (the user's report, measured
  2026-12-26 with some 50 drags read back by script; the Oval's four shapes agree):
  * Held **as the button goes down while something is selected**, they choose how the new marquee
    combines with it. That holds for the whole drag: letting go of the key changes neither it nor
    the cursor's mark.
  * Otherwise they **shape the box**, live until the button is let go: Shift a square (or circle)
    on the longer side, towards the pointer (60 x 30 gave 60 x 60); Alt around the start (60 x 30
    from 100,100 gave 40,70 to 160,130); both a square around the start.
  * A key that chose the combination shapes the box too once it is let go and pressed again, and
    the other key does at once: with Shift held from the press, Alt pressed during the drag adds a
    marquee drawn from the center. Each key counts for itself (Shift+Alt at the press, then only
    Shift let go and pressed again: intersect with a square, not centered).
  * A key first pressed during the drag never combines: the new marquee replaces the old one.
  * **Fixed Ratio and Fixed Size**: Shift doesn't change the box; Alt centers it, on the start
    (Fixed Ratio) or on the pointer (Fixed Size, 64 x 64 at 160,100: from 128,68). An odd Fixed
    Size with Alt was not measured; FireCraft puts the extra pixel right of and below the pointer.
  * FireCraft: `crates/ui-egui/src/marquee_keys.rs` and `DocState::marquee_drag_box`.
* **The cursor over the selection** (Marquee, Oval Marquee or Magic Wand, no Shift or Alt) is a
  white arrow over a small dashed box, the hotspot at the arrow's tip (seen in the running
  Fireworks MX 2026-11-26); the box is white inside and the whole cursor has a white outline, so
  it reads on dark pixels. FireCraft draws a lookalike from shapes (no Fireworks artwork).
* **A click inside the selection ends it**, with either tool, recorded as "Select Pixels". So does
  a Marquee click outside it. A Magic Wand click outside selects there ("Magic Wand Tool").
* **A marquee is cut to the canvas when the button is let go** (measured 2026-11-26 on a
  200 x 150 bitmap filling the canvas). While dragged from -30,40 to 60,100 the outline shows
  whole, past the canvas; let go, it becomes 0,40 60x60 (the Property inspector's marquee
  fields agree). A marquee added with Shift is cut the same way. With Feather 10 the feather
  comes first: the same drag then Delete left alpha 0 right up to the canvas's left edge
  (no fade along it), the fade only at the right, top and bottom; the bounds read 0,30 70x80.
  The Lasso is cut too (a polygon from -30,40 to 38,100 gave 0,40 38x60), in FireCraft as well.
* **The marching ants are screen pixels**, whatever the zoom: 4 black, 4 white, in diagonal
  stripes across the screen (the colour follows x - y: a marquee's top row at y 457 was black
  from x 443 to 446, its bottom row at y 516 from 446 to 449; measured 2026-11-26). FireCraft
  draws them, the crop box's dashes and handles on whole physical pixels, so they stay even at
  any zoom and with display scaling (125%). They used to be canvas pixels long, uneven when
  zoomed and smeared between pixels at 125%.
* **The marching ants run on the selection's outermost pixels**: a marquee 0,40 to 60,100 at
  100% shows its left and top ants on the first selected pixel and its right and bottom ants on
  the last one (x 59, y 99), never on the pixel outside (measured 2026-11-26). FireCraft draws
  every edge of the selection on its selected side, and the marquee's outline while dragging
  the same way.
* One run disagreed: right after a Paint Bucket fill, a drag from inside the marquee drew a new
  marquee instead of moving it. Every other run (with and without a fill first, with and
  without hovering first) moved it; FireCraft always moves it.

FireCraft: `marquee` snaps the rectangle to whole pixels and anti-aliases only ovals. Each corner
goes to the pixel grid line nearest the pointer (`DocState::marquee_box`), as the Crop tool's box
does, and the canvas draws that snapped box while dragging, where the marching ants will run: zoomed
in, what will be selected shows before the button is let go (the user's request, 2026-11-24;
FireCraft once took `floor` of both corners, which agrees with the MX measurement at 100% but
left the end corner up to a pixel behind the pointer when zoomed in). Fireworks MX's own drag
outline zoomed in was not measured; `pixels_contain` and `move_pixel_selection` serve the drag, with a move
cursor over the selection for the Marquee, Oval Marquee, Lasso and Magic Wand tools (Shift or
Alt pressed: they draw a new selection to combine instead). The marching ants show with every
tool, the Brush and Pencil included (they paint inside the selection). Edit > Insert > Empty
Bitmap and the Layers panel's New Bitmap Image keep the selection, which then applies to the new
bitmap.

## Marquee Style: Normal, Fixed Ratio, Fixed Size

The Property inspector of the Marquee and Oval Marquee has **Style** (Normal, Fixed Ratio, Fixed
Size) with two numbers under it, a width (↔) and a height (↕), grayed and showing 0 for Normal.
They are stored as `MarqueeToolMode` (0, 1, 2), `MarqueeToolModeRatioX/Y` and
`MarqueeToolModeWidthX/Y`; both Fireworks MX's and CS6's preferences start at 1:2 and 64 x 64.
The Lasso's inspector has only the Edge ([below](#lasso-and-polygon-lasso)).

Measured on 2026-11-26 in Fireworks MX and in CS6, which behave the same (a 200 x 150 document at
100%, the inspector's marquee X/Y/W/H read after each drag):

| Style, numbers | Drag (canvas) | Marquee |
|---|---|---|
| Fixed Ratio 1:2 | 13,11 by +100,+40 | 13,11 20x40 |
| Fixed Ratio 1:2 | 113,111 by −20,−90 | 68,21 45x90 |
| Fixed Ratio 1:2 | 13,11 by +10,+100 | 13,11 50x100 |
| Fixed Ratio 2:1 | 23,13 by +100,+20 | 23,13 100x50 |
| Fixed Ratio 2:1 | 23,13 by +30,+60 | 23,13 30x15 |
| Fixed Ratio 2:1 | 23,13 by +3,+1 | 23,13 3x2 |
| Fixed Ratio 3:1 | 13,11 by +7,+40 | 13,11 7x2 |
| Fixed Ratio 3:1 | 13,11 by +8,+40 | 13,11 8x3 |
| Fixed Ratio 1:1 | 13,11 by +100,+20 | 13,11 20x20 |
| Fixed Ratio 1:1 | 13,11 by +20,+80 | 13,11 80x80 |
| Fixed Size 64x64 | click at 33,26 | 33,26 64x64 |
| Fixed Size 64x64 | 153,126 to 103,76 | 103,76 64x64 |
| Fixed Size 64x64 | 13,11 to 183,136 | 183,136 17x14 (cut to the canvas) |

* **Fixed Ratio:** the side with the larger number follows the pointer (the height when they're
  equal), whichever way the drag goes; the other is that side times the ratio, rounded to the
  nearest pixel (1.5 up). The box starts where the drag started and grows towards the pointer.
* **Fixed Size:** the box's top-left pixel is the one under the pointer. While dragging it follows
  the pointer; it lands where the button is let go, and a click puts it there. Like any marquee it
  is cut to the canvas.

FireCraft: `DocState::marquee_drag_box` gives the box for each Style; the canvas draws it while
dragging and `marquee` selects it. With Fixed Ratio both ends go to the nearest pixel grid line,
as a Normal marquee's do. The Style and its numbers are kept with the other tool settings.

## The marquee's W, H, X and Y

Fireworks MX's Property inspector shows W, H, X and Y under the Marquee tool's name: the
marquee's bounds, or with no marquee the selection's (200 x 150 at 0,0 on the probe, whose bitmap
fills the canvas). Typing a value **transforms the selected pixels** (measured 2026-11-27, undo
step "Transform"): a 40 x 30 marquee at 13,11 given W 80 stretched the pixels inside to 80 wide,
and the marquee with them; X 100 then moved them, leaving a transparent hole where they had been.
They float until the selection ends: moved onto the green square (Y 60) and away again (X 13), the
square came back untouched.

FireCraft shows the same values (grayed) and Tab goes W, H, X, Y as everywhere; transforming
selected pixels isn't built yet ([roadmap](../roadmap.md), item 3).

## Live marquee (Fireworks CS)

Fireworks CS3 and later add a **Live marquee** checkbox to the Property inspector of the Marquee,
Oval Marquee, Lasso and Magic Wand (on by default; CS6's preferences `MarqueeToolLiveRedo`,
`LassoToolLiveRedo`, `WandToolLiveRedo`; tooltip "Enable live adjustments for marquee tool
settings"). Fireworks MX doesn't have it. Measured in CS6 on 2026-11-26:

* Changing the **Edge** (Hard, Anti-alias, Feather) or the **feather amount** right after a marquee
  redoes that marquee with the new edge. Changing the Magic Wand's **Tolerance** or Edge redoes the
  wand from the same click (tolerance 32 to 230 took in the white around the clicked disc).
  Typed numbers apply on Enter.
* Every change is a **new undo step** with the tool's own name, "Select Pixels" or "Magic Wand
  Tool" (CS6's History panel marks them as not replayable).
* Only the **newest step** is redone: a marquee added with Shift to an earlier one, then given a
  feather, feathered only the added part.
* Only for the **tool that made it**: the Marquee's Edge left an Oval Marquee selection as it was,
  and a Magic Wand selection too.
* **A Move ends it**, and so does **Undo**: after either, changing the Edge changed only the tool's
  setting, also after undoing the Move or a live change.
* Changing the Style or the Fixed Size numbers does nothing to the selection.

FireCraft does the same for the Marquee, Oval Marquee, Lasso, Polygon Lasso (one setting for both
Lassos) and Magic Wand (`DocState::live_reselect`, crates/engine/src/live_marquee.rs). It also
redoes the wand when its
FireCraft-only Anti-alias style changes. While a slider or number is dragged, its changes amend a
single undo step instead of one step for every value passed (FireCraft's choice: Fireworks takes
only typed or picked values). The checkboxes are the tools' own settings (`marquee_live`,
`lasso_live`, `wand_live`), on by default as in CS6.

## Lasso and Polygon Lasso

Measured in Fireworks MX under Wine on 2026-12-04: a 200 x 150 opaque bitmap at 100%, shapes drawn
with xin.py (a drag through given points, or clicks), then Delete and a save; the deleted amount
(255 minus the alpha left) is the selection. The canvas's pixel (X, Y) sat at screen
(97 + X, 124 + Y), and a pointer on that screen pixel gives the point (X, Y), the pixel's corner.
Probes and scripts were in the session scratchpad; the shapes are in the tests
(crates/engine/src/lasso.rs) and `crates/stroke/examples/lasso_probe.rs` rasterizes any polygon
the way each Edge does, for comparing with a Fireworks result.

**The tools.** The Polygon Lasso shares the Lasso's slot (its flyout) and its settings: one Edge
for both (`LassoToolAntiAliased`, `LassoToolFeatherAmount`), **Hard** by default in Fireworks MX,
separate from the Marquee's. FireCraft starts it at Anti-alias, as its Marquee and Magic Wand (the
user's choice, 2026-12-05). L picks either. The inspector has only the Edge (and in Fireworks CS, Live marquee).

**Lasso.** A drag selects the inside of the line the pointer drew, closed back to where it began
when the button is let go ("Select Pixels"). A click without dragging ends the selection, inside
it or out ("Select Pixels"). Pressed inside the selection, a drag moves the selection, as with the
Marquee.

**Polygon Lasso.**

* Each click adds a corner; the sides show in the path blue, with one more to the pointer.
* A drag adds two corners, where it was pressed and where it was let go (what it passed over in
  between doesn't count).
* A click on the first corner closes the polygon, and so does a double-click (the point clicked
  twice is one corner). "On" is a few screen pixels: 5 every way closed; 6 to the right or up
  closed, 6 to the left or down didn't, nor 7 to the right. The closing click adds its own
  point as a corner (clicked 4, 3 from the first corner, the selection had that corner). FireCraft
  closes within 5 screen pixels every way, at any zoom.
* Shift, Alt or both are read at the first click: Shift there and none at the end added to the
  selection; Shift only on the closing click replaced it.
* **Shift on a later corner snaps its side to 8 directions** (measured 2026-12-05), the nearest
  45-degree step, keeping the longer of the horizontal and vertical distances to the pointer (from
  120,30, Shift at 70,110 put the corner at 40,110; from 20,20, Shift at 100,55 gave 100,100; a
  pointer at 23.6 degrees snapped to the diagonal). The line to the pointer shows the snapped
  side. Fireworks MX measures from where the last corner was *clicked*, not where Shift put it:
  after that 100,100 corner (clicked at 100,70), Shift at 180,85 gave 180,70 (horizontal from
  100,70), a side at 20 degrees, and Shift at 110,110 gave 100,110 (vertical from 100,55).
  FireCraft measures from the corner, so every Shift side is one of the 8 directions; the Line
  tool's rule (`path_tool::constrain`) is the same.
* **Over the first corner the cursor gets a small solid square** below right of the loop (within
  the closing distance; 7 pixels away it had none). FireCraft draws its own (`Badge::Square`).
* A click inside the selection before a polygon is begun ends the selection (no polygon starts).
* Escape dropped the unfinished polygon and also ended bitmap editing, choosing the Pointer tool;
  choosing another tool dropped it too (the history then showed only "Edit Bitmap", from the first
  click entering bitmap mode). In FireCraft another tool drops it too, and Escape (the user's
  choice, 2026-12-05):
  * The first Escape only drops the unfinished polygon (any selection stays).
  * With no polygon being drawn, Escape with either Lasso ends bitmap editing (the selection
    with it) and chooses the Pointer tool, as Fireworks MX. (With other tools FireCraft's Escape
    ends bitmap editing and keeps the tool; whether Fireworks MX switches to the Pointer there
    too wasn't checked.)

  Enter closes it too (FireCraft's addition).

**Which pixels.** The polygon is filled with the **nonzero winding rule**: a pentagram drawn as one
loop kept its middle (wound twice) selected, with every Edge.

* **Hard**: the pixels whose centre is inside, only 0 and 255. All of a triangle (3917 pixels),
  pentagon, rectangle (30,30 to 150,100 selected pixels 30-149 by 30-99), triangle with a
  horizontal side and the Polygon Lasso's shapes matched exactly. A centre exactly on the outline
  counted at the right end of a row's span and not at the left, the opposite of Fireworks' path
  fills (`coverage_lasso_hard`); on one side of a bow tie Fireworks MX took 11 such ties the other
  way (rounding in its arithmetic).
* **Anti-alias**: 4 x 4 samples per pixel, 16 per sample, as Fireworks' path fills, with the even-
  odd fills' accounting (a span inside one pixel counts; in a pixel's top sample row each
  contribution is one less, so values are 16k or 16k − 1) but the nonzero rule's spans
  (`coverage_lasso`). The triangle differed in 3 pixels of 25,000, the pentagon in 4, the star in
  20, by one sample (16), where a side crosses a sample row exactly between two samples.
* **Feather**: the anti-aliased selection, feathered as everywhere ([Feather](#feather)).
* Cut to the canvas after the feather, as the Marquee.

**A Fireworks MX quirk not copied.** The Hard pentagram came out 2 pixels lower than drawn (its
bottom points cut off at the row the drawn points reached), reproducibly and whichever corner it
started from; the same star with Anti-alias, and every shape without a doubly wound part, came out
where drawn. FireCraft selects where the lasso was drawn.

FireCraft: `DocState::lasso` (crates/engine/src/lasso.rs) makes the selection from the points;
the canvas keeps them while they're drawn (crates/ui-egui/src/lasso_tool.rs). Not measured: the
Lasso's points when zoomed in (FireCraft takes the pointer's canvas position, so sub-pixel), and
what Fireworks MX draws while a Lasso is dragged (FireCraft: the line in the path blue).


## Selection Brush

FireCraft's own (the user's request, 2026-12-31), in the Lasso's slot (L): painting makes the pixel
selection. Neither Fireworks MX nor CS6 has such a tool.

* **A stroke adds** to the selection, without a key: an area is built up over several strokes, and with
  Shift, as the other marquee tools add, every one of them would begin as a straight line. A click
  adds one dab. Pressing inside the selection paints too, it doesn't drag the marquee.
* **Alt** at the press takes away from it, for the whole stroke; the tip shows a minus sign meanwhile.
  With nothing selected it does nothing.
* **Shift** makes the stroke one horizontal, vertical, or diagonal line from the press, as the Brush's.
* The marching ants show what the selection becomes while the stroke is drawn. It changes when the
  button is let go: one undo step, "Select Pixels". **Escape** drops the stroke; the next one ends the
  selection. The letter keys and the size keys wait until the stroke ends or is paused.
* **P** pauses the stroke, as with the painting tools ([painting.md](painting.md#pausing-a-stroke)), and the
  next press goes on with it: one undo step, with another size, shape, or edge from there on. What is
  selected so far is the selection meanwhile, already in the History, so every command works with it (and
  thereby ends the stroke). Alt at the press finishes a paused stroke that adds, and begins one that takes
  away; one that takes away goes on doing so without Alt.
* **Size** (30), **Round** or **Square** (since 2026-12-31, the user's request), and **Edge** (2%, just
  anti-aliased; 0 is hard) are the tip's, as the Eraser's, with the
  [size and edge keys](painting.md#size-and-edge-keys). A soft edge selects softly, as a feather does.
  Going over a place again, in the same stroke or another, doesn't select it more strongly.

`crates/engine/src/selection_brush.rs` and `crates/ui-egui/src/selection_brush.rs`. The slowest frame of a
stroke over a selection reaching across the canvas takes about 20 ms at 3000 x 2000 and 55 ms at
6000 x 4000 (`selection_brush_timing`), most of it tracing the outline.

## The canvas context menu; New Bitmap Via Copy/Cut

A right-click on the canvas opens one of three menus in Fireworks MX (2026-11-15):

* **While pixels are selected:** Edit ▸ (Cut, Copy, Paste, Paste as Mask, Duplicate, Clone),
  Magnification ▸ (Fit Selection, Fit All, 6% to 6400%), Crop Selected Bitmap, Crop Document |
  New Bitmap Via Copy, New Bitmap Via Cut, Merge Down | Select All, Deselect, Select Similar,
  Modify Marquee ▸, Hide Edges | Save Selection, Restore Selection, Selective JPEG ▸ | Free
  Transform, Numeric Transform... | Insert Hotspot, Insert Slice | Exit Full Screen Mode.
* **With objects selected:** Edit ▸ (Cut, Copy, Copy Path Outlines, Copy HTML Code..., Paste | Paste
  as Mask, Paste Inside, Paste Attributes | Duplicate, Clone | Crop Selected Bitmap, Crop
  Document; seen 2026-12-30) | Magnification ▸, Select ▸ | Hide Selection, Hide Edges |
  Arrange ▸, Transform ▸ | Group, Ungroup | Convert to Symbol, Animation ▸, Symbol ▸, Insert
  Hotspot, Insert Slice, Export Select Slice... | Flatten Selection, Merge Down, Flatten Layers |
  Exit Full Screen Mode.
* **Nothing selected:** Paste, Show All | Magnification ▸, Select All, Flatten Layers | Modify
  Canvas ▸ | Insert New Button..., Insert New Symbol..., Insert Empty Bitmap | Import...,
  Export..., Export Preview... | Toolbars ▸, Panels ▸ | Preferences... | Exit Full Screen Mode.

**New Bitmap Via Copy / Via Cut** (also Edit > Insert > Bitmap Via Copy / Bitmap Via Cut, same undo
step names): the edited bitmap's pixels inside the marquee become a new bitmap right above it in
its layer (only that bitmap's pixels, not others under the marquee); Cut clears them from the
source. The marquee stays and the new bitmap is the one being edited (pencil), selected. Undo
steps: "New Bitmap Via Copy", "New Bitmap Via Cut".

FireCraft shows the same three menus (`menus::context_menu`; not with the Zoom tool, whose
right-click zooms out). Items it has are the same commands as in the menu bar; the others are
disabled. Not captured from Fireworks: the Modify Marquee, Select, Toolbars and Panels
submenus (FireCraft lists Expand/Contract/Border/Smooth Marquee and its Select menu's items, and
leaves out Toolbars and Panels).

## Deleting selected pixels

Fireworks MX (2026-11-15), red at 10,10 100x80, marquee 0,0 to 60,100, Delete (undo step
"Delete"): while bitmap editing goes on red keeps its size (0,0 200x150 as MX edits it); at "Exit
Bitmap Mode" it shrinks to the pixels left, 60,10 50x80. A bitmap whose pixels were all deleted is
removed from its layer at Exit Bitmap Mode (in that step; undo brings it back).

FireCraft has no separate bitmap mode, so it shrinks the bitmap right away, in the Delete step:
Delete, Edit > Clear, Edit > Cut and the source of New Bitmap Via Cut all trim the bitmap to its
remaining pixels (`DocState::shrink_bitmap`); a hole in the middle leaves the bounds as they are.
A bitmap emptied completely stays while it is being edited (the marquee still applies to it) and
goes away when bitmap editing ends or it is deselected, as an Insert > Empty Bitmap one does.

Any exit from bitmap mode shrinks the edited bitmap in Fireworks MX, even when no pixel changed: on
a flat image opened as one 200 x 150 bitmap (pixels covering 10,10 170x120), a Magic Wand click
then Escape left 10,10 170x120 ("Exit Bitmap Mode"). A bare Escape right after opening, with
nothing done, changed nothing and recorded nothing. FireCraft's `exit_bitmap_mode` (Pointer tool,
Escape) shrinks the bitmap the selection applied to in the same step; strokes, fills and deletes
shrink it as they finish ([painting.md](painting.md#which-bitmap-a-stroke-paints-on)).

## Marquees on empty canvas

| Situation | Fireworks MX |
|---|---|
| Nothing selected; marquee 120,10 to 190,45 on empty canvas | A marquee like any other ("Select Pixels") |
| Then the Paint Bucket inside it | A new bitmap on top of the current layer (Layer 2), filled inside the marquee, being edited (pencil); 0,0 200x150 while edited; the marquee stays ("Fill") |
| Red being edited; marquee 10,100 to 60,140, away from red's pixels | The marquee applies to red, which becomes 0,0 200x150 while edited |
| Then the Paint Bucket inside it | The fill goes into red; no new bitmap |

FireCraft: a pixel selection can have no bitmap (`target: None`). The Paint Bucket, the Gradient
tool and Brush/Pencil strokes then make a new bitmap on top of the current layer, confined to the
selection, and that bitmap becomes the one the selection applies to. For a bitmap being edited,
fills and strokes inside the selection may reach past its pixels: FireCraft grows it to cover the
selection and trims it afterwards to its old rectangle plus what was painted (Fireworks keeps it
canvas-sized until bitmap editing ends). Undoing the fill removes the new bitmap and leaves the
marquee without one.

## FireCraft

* `PixelSelection` holds the mask with its canvas position (`x`, `y`) and the bitmap it applies
  to (`target`). Commands crop it to their bitmap (`PixelSelection::on`). A marquee's mask
  covers the marquee itself, so the part beyond the bitmap it was drawn on counts for any other
  bitmap picked later.
* Each undo step keeps the selection from before the step (`history::Selected`, with masks
  shared between steps while they don't change). Undo brings back the pixel selection and the
  bitmap it applied to. Without a pixel selection, undo keeps the objects selected now, as before.
* Steps: Select Pixels (marquee, Magic Wand), Edit Bitmap (Layers panel), Layer Change, Deselect
  (Select > Deselect or a click with a marquee tool), Select All, Select Inverse, Feather.
  Picking the bitmap that's already being edited records nothing.
* The Layers panel shows a pencil in the lock column of the bitmap being edited.
* Choosing the Pointer tool (from the Tools panel, V or the menu) or pressing Escape ends bitmap
  editing (`DocState::exit_bitmap_mode`): the marquee goes as one undo step, "Exit Bitmap Mode",
  and the bitmap that was edited stays selected with its handles. An empty bitmap (Insert > Empty
  Bitmap) nothing was put into goes away, with no undo step, as measured in Fireworks MX. Escape
  does this only when nothing else is using it: no dialog, pop-up or text field, no text being
  edited, no stroke or live edit in progress, and not with the Pen tool.
* While pixels are selected the canvas shows only the marquee, no object box or handles (as in
  Fireworks MX).
* Unmeasured: what MX does when a vector object's row is clicked with a marquee active (FireCraft
  ends the marquee and selects the object, with no undo step), and whether tools other than the
  Pointer also end bitmap editing.

A Bitmap symbol's instance counts as a bitmap for all of these; Delete and Cut erase in the symbol
([symbols.md](symbols.md#bitmap-symbols-firecraft-2026-12-30)).

## Feather

Select > Feather, and the Edge "Feather" of the Marquee, Lasso, and Magic Wand tools and of Convert Path to
Marquee. Measured on 2026-12-30 by script (`dom.selectFeather(n)`, `dom.setPixelMask`,
`dom.selectSimilarFromPoint`), 1 to 60 pixels.

* Two box blurs, each the amount plus 1 wide: averages with weights falling off evenly, reaching exactly the
  amount to either side of the edge. For 4, across a straight edge: 10, 30, 61, 102 | 153, 193, 224, 244.
* The arithmetic: bytes; both blurs across, rounded down, then both down, rounded down.
* FireCraft (`Mask::feather`, `Mask::tent`) draws every pixel the same: in Fireworks MX for 12 amounts on
  20-odd hard shapes and two on soft ones, in CS6 (which feathers as MX does) for 1, 4, 10, and 25.
* An oval marquee and the Magic Wand feather their **anti-aliased** outline: feathering what MX draws for
  Anti-alias gives its Feather exactly (the Lasso's was not looked at again).
* Still different: an oval's anti-aliased outline itself. For one of 160 x 100, 156 edge pixels are off, by one
  of a pixel's 16 samples at most (Hard is the same); feathered by 4 that leaves 2 levels, by 10 one.
* Select > Feather sees nothing selected beyond the canvas, so a marquee touching its edge fades there too. A
  tool's Feather comes before the marquee is cut to the canvas, so that one stays fully selected at the edge.
* **Not copied:** in a rectangle or oval marquee made with Feather, MX's bottommost row, the faintest, comes out
  about twice as strong as it should (110 for 63 with Feather 1, 2 for 1 with 10).
* Up to 250 pixels.

FireCraft used three box blurs before, a little wider and up to 15 levels off.

## Expand and Contract Marquee

Select > Expand Marquee... and Contract Marquee..., also under Modify Marquee in the canvas's context
menu. Measured in Fireworks MX on 2026-12-27 with `dom.selectAdjustPixelSel("expand", n)` (also
"contract", "border", "smooth") on nine masks set with `dom.setPixelMask`, 1 to 25 pixels, read back by
deleting the selected pixels.

| | Fireworks MX | FireCraft |
|---|---|---|
| Expand by 1 to 4, Contract by 1 to 13 | The edge moves by exactly that; corners pointing outward are rounded when expanding, and stay sharp when contracting | The same, with MX's discs up to 4: a pixel grows to 3x3, 5x5, then 7x7 and 9x9 without their corners |
| Expand by 5 and more, Contract by 16 | Expands 1 pixel too far (up to 2 for 25); contracts by 15 for 16 | Exactly the amount, round corners |
| Small parts | A single pixel grows to 9 pixels across for 4 and 5, but only 7 for 6 and 7: MX seems to blur and cut off. Contracting widens a one-pixel hole too little in the same way | Every part grows alike |
| Soft edges | Become hard | Stay as soft as they were; the edge moves |
| Contract at the canvas's edge | Moves in from there too | The same |
| Nothing left | The marquee goes | The same; the bitmap stays selected |
| Dialog | Starts at 10, at least 1, no preview | Starts at 10, then the last amount used (each command its own; kept with the tool settings), 1 to 250, the marching ants show the result meanwhile |

Expanding goes as far as the canvas, or the bitmap being edited if that is larger. Each is one undo step,
"Expand Marquee" or "Contract Marquee" (the names of MX's dialogs; MX's step names were not looked at).
Code: `Mask::grow` and `Mask::shrink` in `crates/raster/src/mask.rs` (4000 x 3000 pixels: 17 to 183 ms),
`DocState::resize_marquee`.

In this dialog and Border and Smooth Marquee's, the number is dragged to change it, as Opacity is (Shift:
slower), or typed, also without clicking into the box first; Up and Down step it. The app's keyboard
shortcuts are off while one of them is open; holding Space still pans.

## Border Marquee

Select > Border Marquee..., also under Modify Marquee in the canvas's context menu: a soft band along the
marquee's edge replaces it. Measured in Fireworks MX on 2026-12-30 in the same way, on nine masks, 1 to 25
pixels.

MX grows the marquee and shrinks it by half the width (rounded up), takes what lies between, and averages
that with weights falling off evenly over the same distance (the [Feather](#feather) of half the width). So the
band is as wide as asked where it is half selected, half of it on either side of the edge, and fades out at
twice that. An odd width gives the same as the next even one. Where the marquee touches the canvas's edge,
the band runs along that too, inside.

| | Fireworks MX | FireCraft |
|---|---|---|
| Straight edges, 1 to 8 | Across the edge, for 4: 28, 85, 170, 226, 226, 170, 85, 28 | The same (3 as 4; MX gives 3 the band of 1 and 2); every pixel of a rectangle's up to 6 |
| Wider | Grows and shrinks 1 pixel too far for 10, 16, and 25 (as Expand does); 13 is right | Exactly the width |
| Curves and small holes | Shrinks by squares from 5 on, so the inner half is wider along diagonals (up to 35 levels of 255 off for a circle at 5) | Equally wide all around |
| Small parts | A single pixel's band is too small from 10 on, and nothing is left for 25 | Every part alike |
| Soft edges | Become hard first; a half-selected area stays selected throughout | Stay soft: a half-selected area gets a half-selected border |
| Dialog | Starts at 10 | "Width", starts at 10, then the last width used; 1 to 250, previewed |

One undo step, "Border Marquee". Code: `Mask::border` in `crates/raster/src/mask.rs` (4000 x 3000 pixels:
0.13 to 0.3 s in a debug build), `DocState::resize_marquee`.

## Smooth Marquee

Select > Smooth Marquee..., also under Modify Marquee in the canvas's context menu: rounds corners off and
drops bumps, notches, and specks. Measured in Fireworks MX on 2026-12-30 in the same way, on 20-odd shapes,
hard and soft, 1 to 25 pixels.

MX averages the marquee with [Feather](#feather)'s two box blurs, each 1.6 times the amount plus 1 pixels wide (rounded down: 2,
4, 5, 7, 9, 10, 12, 13 for 1 to 8, 17 for 10, 41 for 25), and selects what comes out at 128 or more. Straight
edges stay where they are; what is smaller than about the amount goes.

| | Fireworks MX | FireCraft |
|---|---|---|
| Hard edges | A 7x7 square by 2 loses its 4 corner pixels, by 5 all of it | The same, every pixel, for all 12 amounts measured (and CS6's for 3 and 10) |
| Soft edges | Smoothed, then made hard | Stay as soft as they were: the outline of every strength is smoothed by itself (as many as fit in the time for large ones, at least 16, and in between from how close each came) |
| The canvas's corners | Rounded too (nothing is selected beyond them) | The same |
| Nothing left | The marquee goes | The same; the bitmap stays selected |
| Dialog | Starts at 10 | "Radius", starts at 10, then the last one used; 1 to 250, previewed |

One undo step, "Smooth Marquee". Code: `Mask::smooth` in `crates/raster/src/mask.rs` (4000 x 3000 pixels in
a debug build: 0.1 s with hard edges, 1.2 s with soft ones), `DocState::resize_marquee`.
