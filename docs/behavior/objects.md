# Objects: selecting, arranging, grouping

## Selecting

* **Pointer** (V): click an object to select it (Shift adds or removes); groups are selected
  whole. A selected path is shown by its own outline, highlighted, with a filled 5 x 5 blue
  (#00A8FF) square at every point, corner or curve, of open and closed paths alike, and no
  handles (Fireworks MX, measured 2026-12-11); other
  objects and rectangles by their bounding box with corner handles. Pressing inside the selection's box drags the selection even where another object lies
  on top (Fireworks). Objects are picked where they have pixels (a pixel test, 2 px tolerance),
  not by bounding box. **Select Behind** (the Pointer's flyout) selects the next object down at
  the same spot on each click.
* **Selection band** (Pointer dragged from empty canvas): a thin black rectangle; on release every
  object whose **bounding box** it overlaps is selected, objects only partly inside included.
  Shift+drag toggles the objects it touches (adds the unselected, removes the selected). Measured
  in Fireworks MX on 2026-11-15: a band from 2,2 to 115,95 selected a red bitmap at 10,10 100x80
  and a blue one at 80,50 100x80 it only partly covered; a band in the empty top-left corner of a
  sparse diagonal of single pixels (glowpx.png: 129x169 bitmap at 704,423) selected it, while a
  band just outside the box, over its glow only, didn't. Not an undo step. Hidden and locked
  objects and layers are skipped, as with Select All. This is the easy way to pick objects with
  few pixels, which a click hits only on a pixel.
* **Mouse highlight** (Preferences > Editing, on by default, as in Fireworks): with the Pointer,
  the object a click would select is outlined in red under the mouse (a path along its own
  outline with red squares at its points, other objects by their box); with Select
  Behind, the object its click would pick (the one below the selection at that spot); with the
  Subselection tool, the member inside a group.
* **Subselection** (A): selects inside groups, down to the innermost member under the pointer
  (a group's members, a masked group's content); for paths it also selects and edits points
  (see [paths.md](paths.md)). A selected member can be moved, transformed, given effects,
  opacity and blend mode, reordered (Arrange), duplicated and deleted, all within its group;
  deleting a group's last member removes the group.
* **Ctrl: a temporary Pointer.** Holding Ctrl (Cmd on a Mac) with any tool but a selection tool
  gives the Pointer until it's let go: the black arrow, and a click selects and a drag moves as
  the Pointer's do. The Tools panel shows the Pointer as the active tool while Ctrl is held,
  wherever the mouse is (over the canvas, a panel or the empty workspace), and the chosen tool
  again when it's let go. Measured in Fireworks MX on 2026-12-06 with
  every tool (circles_hi.png plus a rectangle; Ctrl held, then the pointer over the rectangle,
  a click, a drag 30,10): the Pointer for Select Behind, Marquee, Oval Marquee, Lasso, Polygon
  Lasso, Magic Wand, Brush, Pencil, Eraser, Blur, Rubber Stamp, Eyedropper, Paint Bucket,
  Gradient, Line, Rectangle, Ellipse, Text, Freeform, Hotspot, Slice, Hand and Zoom; the
  **Subselection tool** (white arrow) for the **Pen** and the **Knife**. The Pointer,
  Subselection, Scale and Crop tools keep their own behaviour (Crop: the crop cursor, a click
  crops). It doesn't apply in the middle of a Polygon Lasso (Ctrl+click adds a corner, the lasso
  cursor stays) or while a text block is being edited (the I-beam stays; Ctrl+click on another
  object leaves the text selected). **In bitmap mode** Ctrl never selects or moves objects
  (measured the same day, the top bitmap of circles_hi.png double-clicked): it moves pixels
  instead, which FireCraft doesn't do yet (roadmap item 3), so FireCraft gives no temporary
  tool there. FireCraft decides at the press: a drag begun with Ctrl
  stays the Pointer's when Ctrl is let go, and Ctrl pressed during a drag is the tool's own
  modifier (a rectangle drawn sub-pixel, below).
* **Select > Superselect** (Ctrl+Right) selects the groups the selected members are in;
  **Subselect** (Ctrl+Left) selects the members of the selected groups.
* Select All (Ctrl+A) selects every object in visible, unlocked layers, except hidden and
  locked objects; Deselect (Ctrl+D).
* Hidden and locked objects can't be selected on the canvas or with Select All; locked ones
  can't be selected from the Layers panel either. **A hidden object picked in the Layers
  panel shows**, as an undo step "Show Object" (below).

### Hidden objects

Fireworks MX, 2026-12-05 (a hidden rectangle beside a bitmap, under Wine): a hidden object
can't stay selected while hidden. A click on its row in the Layers panel selects it and shows it;
Shift+click adds it to the selection and shows it the same way. Showing it this way is not an
undo step (Edit read "Can't Undo" after it) and doesn't mark the document changed (no `*` in the
title).

The eye in Fireworks MX: hiding the selected rectangle was the undo step "Hide Selection" and
cleared the whole selection (the bitmap selected with it was deselected too).

**FireCraft differs on purpose** (the user's choice, 2026-12-06):

* Picking a hidden object shows it as in Fireworks MX, but as an undo step, **"Show Object"**
  (`DocState::show_picked`; objects picked together from a mask's content row in one step).
  Undo hides it again and deselects it; the document is marked changed. With pixels selected,
  picking a hidden bitmap shows it and edits it.
* Hiding an object with its eye ("Hide Object") deselects **only that object** and anything
  selected inside it; the rest of the selection stays. Hiding a layer (not an undo step)
  deselects only the objects selected in that layer. Locking an object deselects only it, and
  locking a layer deselects nothing, as before.
* After undo and redo, hidden objects leave the selection (redoing "Hide Object" doesn't leave it
  selected).

Not measured in Fireworks MX: a member of a hidden group, an object in a hidden layer.

Only a script can select a hidden object in Fireworks MX (`fw.selection = [...]` in a `.jsf`).

## Commands

| Command | Shortcut | Notes |
|---|---|---|
| Cut / Copy / Paste | Ctrl+X / C / V | shared with Fireworks through the system clipboard ([clipboard.md](clipboard.md)) |
| Paste as Mask / Paste Inside | Ctrl+Alt+V / Ctrl+Shift+V | the clipboard's objects as the selected object's mask, or inside it ([masks.md](masks.md)); Ctrl+Alt+V is Fireworks CS6's (MX has none) |
| Paste Attributes | Ctrl+Alt+Shift+V | the copied object's opacity, blend mode, effects, fill, stroke and text formatting on the selected objects ([clipboard.md](clipboard.md#paste-attributes)) |
| Clear | Backspace / Delete | with path points selected (Subselection, Pen) removes the points instead |
| Duplicate / Clone | Ctrl+Alt+D / Ctrl+Shift+D | Duplicate offsets the copy by 10 px; Clone keeps it in place |
| Alt+drag | (Pointer) | copies the selection and drags the copies (see below) |
| Group / Ungroup | Ctrl+G / Ctrl+Shift+G | the group takes the place of the topmost grouped object |
| Arrange | Ctrl+Up/Down (Shift: to front/back) | within each layer, or within a group for members |
| Align | Ctrl+Alt+1..7, 9 | left, centre, right, top, centre, bottom; distribute widths/heights (the objects between the outermost land on whole pixels); more in Window > Align ([align.md](align.md)) |
| Rotate / Flip | Ctrl+Shift+9 / 7 | Modify > Transform; also Numeric Transform (Ctrl+Shift+T) |
| Convert to Symbol | F8 | see [symbols.md](symbols.md) |
| Flatten Selection | Ctrl+Alt+Shift+Z | the selected objects become one bitmap (below) |
| Merge Down | Ctrl+E | the selected objects go into the bitmap below them (below) |
| Flatten Layers | | every layer becomes one, objects kept (below) |
| Arrow keys | (Shift: 10 px) | nudge the selection, or the selected path points |
| Ctrl+Alt+arrow keys | (Shift: 10 screen px) | FireCraft's own: nudge by one **screen** pixel, at most one canvas pixel (below) |

Group, Ungroup, Break Apart and Convert to Symbol don't act on members selected with the
Subselection tool yet (roadmap).

## Flatten Selection

Modify > Flatten Selection (Ctrl+Alt+Shift+Z, also in the canvas context menu with objects
selected) turns the selected objects into one bitmap of what they draw. Measured in Fireworks MX
on 2026-12-05 with JSF `dom.flattenSelection()` on probes from
`crates/ui-egui/examples/flatten_doc.rs` (two layers: a rectangle, a soft-edged gradient disc at
60% opacity, an ellipse with Multiply and a drop shadow, a rectangle at 70% with a 4 px stroke,
a rectangle hanging off the canvas; a bitmap with a transparent margin and a hidden rectangle);
the undo step was read from the Edit menu after the shortcut.

* **One bitmap, named "Bitmap"**, at 100% opacity, Normal, no effects: opacity, blend modes,
  strokes and effects are drawn into it. The objects are drawn over transparency, among
  themselves only (the canvas and unselected objects don't show through, so Multiply onto nothing
  is the colour itself).
* **Where**: at the place of the bottom selected object, the lowest one in the lowest layer;
  unselected objects between the selected ones stay where they were (above it). The order the
  objects were selected in doesn't matter. Objects from other layers leave their layers. The
  current layer stays as it was, even when the bitmap lands in another layer.
* **Size**: the pixels drawn, trimmed of transparent edges (a 60 x 60 bitmap with only its
  middle 20 x 20 drawn becomes 20 x 20), with the stroke and shadow (a 100 x 100 ellipse with the
  default drop shadow: 108 x 108; a 130 x 60 rectangle with a 4 px centred stroke: 134 x 64 from
  2 px up and left). **Not cut to the canvas**: a rectangle hanging off it keeps its whole size.
* **Hidden objects**: only a script can select them ([Hidden objects](#hidden-objects); the
  Layers panel shows them when picked), and these results come from `fw.selection`. Among
  shown ones they draw nothing and are removed. Flattened alone, a hidden rectangle became a
  shown, fully transparent bitmap of its size (its pixels gone). FireCraft does the same, for
  its scripts once they come (roadmap: JSF); from its own UI, as in Fireworks MX's, a selection
  never holds a hidden object.
* The new bitmap is selected; undo step "Flatten Selection".

FireCraft (`DocState::flatten_selection`, crates/engine/src/flatten.rs) draws the objects with
its renderer and does the same. Compared with `crates/engine/examples/flatten_compare.rs` on 14
cases: placement, size and selection match in all. Pixels match exactly for rectangles, strokes,
the disc and opacity, apart from one level where the 60% disc lies over the rectangle (2 pixels).
Where the Multiply ellipse and its drop shadow are drawn they differ by 1 level (a few by 2 to 4;
about 700 pixels in the cases with the ellipse), and by up to 10 at the shadow's faint edge
(alpha under 20): the rounding of effects and blending still open for the canvas too
([effects.md](effects.md)), not something of flattening's own (the probe's canvas, drawn by
both, differs in the same place: 181 pixels by up to 2 levels over white). Not measured: groups, masks, symbols and text (drawn
as the canvas draws them), slices and hotspots (FireCraft leaves Web Layer objects out).

**Inside a group or mask** (measured in Fireworks MX on 2026-12-09: `fw.selection` set to a
masked object's `mask.element`, or to a member of a group or group mask, then
`dom.flattenSelection()`; files in `~/Documents/work/probes/flatten_mask_mx/`):

* **A mask** becomes a bitmap mask the **size of the canvas** at (0, 0), keeping its name.
  A grayscale vector mask's pixels are stored gray (Fireworks' luma, the blend modes' 109/366/37
  weights: a fill of (32, 80, 192) became 77, a yellow stroke 236; transparent pixels white), and
  the mode stays. A path-outline mask keeps its colours and becomes an **alpha-channel** mask, so
  its stroke now masks too (the look can change; it is what MX does).
* **A member of a group mask** becomes a canvas-sized bitmap in its own colours (also in a
  grayscale mask), named as it was; the group and the mode stay.
* **A member of an ordinary group** becomes a bitmap trimmed to what it draws, as at the top
  level (a 70 x 90 rounded rectangle with a 5 px stroke: 75 x 95), named as it was.

* **Several members of one group** (the bottom and top of three, the middle one unselected)
  become one unnamed bitmap trimmed to what they draw, at the bottom one's place; the unselected
  member stays above it.
* **A member of a masked object's content** becomes a trimmed bitmap, named as it was, in its
  place in the content (in a grayscale-masked object too).

FireCraft (`DocState::flatten_nested`) does the same: all six cases come out byte for byte as MX
saved them (same structure, mode, place, size, name and pixels; files in
`~/Documents/work/probes/flatten_mask_mx/` and `mask_commands_mx/`). Objects from different
lists can't be flattened together (the command is disabled).

## Merge Down

Modify > Merge Down (Ctrl+E; also in the canvas context menu with objects selected) merges the
selected objects into the bitmap below them. Measured in Fireworks MX on 2026-12-06 with JSF
`dom.mergeDown()` on `merge.png` from `crates/ui-egui/examples/merge_doc.rs` (Layer 1: a ramp
bitmap "base", a soft disc bitmap "disc" at 60%, a red rectangle, a Multiply ellipse with a drop
shadow; Layer 2: a green rectangle with a stroke at 70%, a bitmap "top" with a drop shadow, an
orange rectangle), plus the menus and undo step read in its UI:

* **Into what**: the next object down from the bottom selected object: below it in its layer
  or, from a layer's bottom object, the top object of the layers below. Empty layers and hidden
  objects are passed over (green, at Layer 2's bottom, went into the disc at Layer 1's top, past
  an empty layer in between too; with the disc hidden it went into "base"). That object must be a
  bitmap: over a vector object (the ellipse over the rectangle; "top" over the green rectangle) or
  with nothing below (base), Merge Down is **disabled** in the Modify menu (JSF: an error). With
  only hidden or locked layers below, there was nothing to merge into either; whether Fireworks MX
  passes over them or stops at them wasn't told apart (FireCraft passes over them). FireCraft
  also stops at an object locked with Fireworks CS's per-object lock.
* **The result** is what Flatten Selection makes of that bitmap and the selected objects together
  ([Flatten Selection](#flatten-selection)), at the bitmap's place: the bitmap's name ("disc"),
  opacity (60%) and effects ("top"'s drop shadow) are drawn in and go; trimmed, not cut to the
  canvas; one bitmap even for objects from other layers (red in Layer 1 and orange in Layer 2
  both went into the disc). Unselected objects between the bitmap and the selected ones stay,
  above the result. The result is selected; the current layer stays. Undo step "Merge Down".
* **Disabled with pixels selected** (a marquee while editing a bitmap), as Flatten Selection and
  Flatten Layers are.

FireCraft (`DocState::merge_down`, crates/engine/src/flatten.rs) does the same; with
`crates/engine/examples/flatten_compare.rs` on six cases the place, size and selection match,
and the pixels are exact except where the Multiply ellipse and its drop shadow are drawn (the
rounding noted under Flatten Selection). The four selections Fireworks MX refused are refused.

## Flatten Layers

Modify > Flatten Layers (also in the canvas context menus with objects or nothing selected).
Measured in Fireworks MX on 2026-12-06 with JSF `dom.flattenDocument()` (its name for it) on
`layers.png` from `merge_doc.rs` (Layer 1, Layer 2 hidden, Layer 3 locked, Layer 4 current, each
with a rectangle; Layer 4 also a bitmap), then with an object hidden and a second frame added,
on `frames.png` and `frames_shared.png` (same example), and from the Modify menu:

* Every layer but the Web Layer becomes **one layer named "Layer"**, at the bottom, visible,
  unlocked and the current layer; the Web Layer stays on top.
* The objects **stay objects** (not drawn into a bitmap), in their stacking order: the bottom
  layer's first.
* **What isn't shown is deleted**: the hidden layer's objects and a hidden object in a shown
  layer went. The locked layer's objects came in.
* **Frames**: each frame keeps its own objects (a rectangle drawn in frame 2 stayed in frame 2
  only). A layer **shared across frames** has its objects **copied into every frame** it is shown
  in, and the new layer is **not shared**, even when every layer was (`frames_shared.png`: two
  shared layers over two frames gave an unshared "Layer" with both rectangles in each frame). A
  layer hidden in one frame loses its objects in that frame only, shared or not
  (`frames.png`: three frames, a shared layer, a layer hidden in frame 2, a shared layer hidden in
  frame 3). The current frame makes no difference.
* **Disabled with a single layer** besides the Web Layer (the user noticed; flattening it would
  only rename it), and with pixels selected. Undo step "Flatten Layers".

FireCraft (`DocState::flatten_layers`) does the same; on `layers.png`, `frames.png` and
`frames_shared.png` its result has the same layer, the same objects in the same order in every
frame and the same flat image as Fireworks MX's
(`crates/engine/examples/flatten_layers_probe.rs`). Selected objects stay selected in their new
places. FireCraft can't yet share a layer across frames or hide it in some frames from its UI
(it keeps both as read from files).

## Alt+drag duplicates

With the Pointer (or Select Behind), dragging with Alt held drags copies of the selection and
leaves the originals where they were, as in Fireworks MX (measured 2026-11-18):

* Each copy goes **just above its own original** in the stacking order (two non-adjacent
  objects give two copies, each over its original), unlike Edit > Duplicate, which stacks the
  copies together.
* The copies end up selected; the whole drag is one undo step, "Duplicate".
* Pressing on an unselected object with Alt selects it first and copies it.
* **Alt's state when the mouse button is let go decides**: Alt pressed only during the drag
  still duplicates, and Alt let go before the button makes it a plain Move. FireCraft switches
  the live drag the moment Alt changes, so what you see is what you get.
* An Alt+click that doesn't move makes no copy.

Ctrl+Alt+drag duplicates too, in Fireworks MX and in FireCraft. That helps on Linux desktops
that use Alt+drag to move windows (MATE's default "Movement Key"): there Fireworks MX under
Wine never gets a plain Alt+drag, but Ctrl+Alt+drag still reaches it. FireCraft got plain
Alt+drag on the same MATE desktop (checked 2026-11-18).

## Layers panel

* Each object is a row under its layer, with its own **eye** (show/hide) and **lock** (from
  Fireworks CS; stored as the object's `LCKb`, which Fireworks MX ignores). Hiding or locking an
  object deselects it; each toggle is one undo step.
* Click a row to select the object (Shift adds); double-click to rename it (`OBNs`); drag rows
  to restack objects or move them to another layer, drag a layer's row to reorder layers.
* Rectangles drawn as Fireworks rectangle primitives are labelled "Rectangle", other paths
  "Path", as in Fireworks.

## Moving

Objects follow the pointer while dragged ("Show objects while moving them" in Preferences; off
shows only an outline, for slower PCs). The Scale, Skew and Distort tools and rotating preview
live under the same preference.

**Shift while dragging** keeps the move to one of eight directions (measured in Fireworks MX
2026-12-11: Shift+drags of a circle, positions read back by script; Shift pressed after the mouse
button, as Shift at the press adds or removes the object from the selection). Diagonal when the
shorter side of the drag over the longer exceeds sin 22.5 degrees, 0.38268: Fireworks compares the
slope with a sine, so it turns diagonal at about 21 degrees (151/394 diagonal, 153/400 not, at
every length tried and in every quadrant). A diagonal move takes the longer side's length on
both ((50, 40) moves (50, 50)); otherwise only the longer side moves ((60, 20) moves (60, 0)).
What Shift says at each moment counts, live and at the release, with Alt (copies) and Ctrl
(sub-pixel) too. The Subselection tool moves objects (and path points) the same way. Inside the
Scale, Skew and Distort tools' box FireCraft does too, at the user's request: Fireworks MX's
transform tools move freely with Shift ((50, 40) moved (50, 40), Shift pressed before or after
the button; measured the same day).

**Sub-pixel moves** (FireCraft's own, the user's design, 2026-11-28 and 2026-12-06; not in
Fireworks MX):

* **Ctrl while dragging with the Pointer** moves by the exact offset instead of whole pixels,
  live and at the release; what Ctrl says at each moment counts (pressed mid-drag it goes exact,
  let go it snaps back to whole pixels), as Alt does for duplicating, and Ctrl+Alt+drag
  duplicates sub-pixel. The Subselection tool's Ctrl does the same for objects (the user's request,
  2026-12-24; path points always move exactly). Only with the tool itself chosen: Ctrl held with
  another tool gives the temporary Pointer or Subselection tool, whose Ctrl is taken (whole pixels).
* **Ctrl+Alt+arrow keys** move the selection (with the Subselection and Pen tools, the selected
  path points) one **screen** pixel: at 400%, a quarter of a canvas pixel; zoomed out, never more
  than one canvas pixel, as a plain arrow key. Shift: ten screen pixels, at most ten canvas
  pixels. Fireworks MX's Ctrl+Left/Right stay Subselect/Superselect. The crop box and the marquee
  move by whole pixels only, so these keys leave them be. Each press is a "Move" undo step.
* A fraction **resamples bitmaps** (their pixels sit on the grid) with the Interpolation
  preference, as Ctrl with the Scale tool does; paths and text just move. So do symbol instances,
  and the bitmaps in them show the fraction ([symbols.md](symbols.md)).
  Whole steps copy pixels exactly. A drag resamples once from where the drag began, but each key
  press resamples again, so many fine nudges soften a bitmap more than one move would. Objects
  slow to render (heavy effects) move as pictures of themselves during a Ctrl drag, as with the
  Scale tool, and are redrawn at the release.

## Interpolation

Fireworks MX's Preferences > General > Interpolation ("Set the default pixel transformation
algorithm": Bicubic, Bilinear, Soft, Nearest Neighbor; Bicubic by default) is the preference
key `EditTransformMode` (Bicubic 1, Soft 3; measured 2026-11-16). FireCraft's Preferences >
Interpolation does the same job: bitmaps scaled, rotated, skewed or distorted (the tools,
Rotate/Flip, Numeric Transform, the Property inspector's W and H) are resampled with it. Turns by 90 degrees, flips and
whole-pixel moves copy pixels exactly whatever the choice. Image Size keeps its own choice
(`ImageSizeTransformMode`; setting General to Soft left Image Size at Bicubic); MX also has
`ExportTransformMode` (export scaling) and `AliasTransformMode` (unknown), not used yet. The
kernels are standard ones, not yet measured against MX's ([canvas-size.md](canvas-size.md#not-matched-yet)).

## Property inspector W, H, X and Y

With objects selected the Property inspector shows their box: W, H, X and Y, as the whole
pixels it covers (see below; several objects: the box around them all, as in Fireworks MX; an animation symbol: its
whole motion, see [symbols.md](symbols.md)). W and H scale the objects keeping the box's left
side or top; X and Y move them. Fireworks MX records all four as **"Transform"**, for paths and
bitmaps alike (the user checked, 2026-11-24). A whole number in X or Y moves by whole pixels from
the shown, rounded position, so an object at a sub-pixel place (from an earlier Ctrl transform) keeps its
soft edges as a Pointer drag does instead of snapping onto the grid. An animation's W and H stay
greyed: they cover the motion, which scaling the instance doesn't map onto. Typed values apply on
Enter or on leaving the field; dragging a field changes the objects as it goes, each step scaling
the objects as they were when the drag began (bitmaps are resampled once), one undo step on
mouse up.

### Sub-pixel steps from the Property inspector (keep this)

A FireCraft feature the user relies on (chosen 2026-11-24; `firecraft_engine::covered_pixels` and
`from_shown` in crates/ui-egui/src/inspector.rs, each with a unit test):

* **The fields show the pixels covered.** X and Y are the pixel holding the box's left and top
  edges; W and H count every pixel column and row the box touches, partly covered (soft) ones
  included. The selection box on the canvas outlines the same pixels, so the numbers, the box and
  the drawn pixels agree. W and H are the object's own outline: a path's stroke can reach further.
  A symbol of bitmaps is drawn on whole pixels, so those are what it shows ([symbols.md](symbols.md)).
* **A typed value applies as a change from the shown one** (`real + (typed - shown)`). Whole
  numbers move or resize by whole pixels and keep a sub-pixel edge's look; a fraction adds a
  sub-pixel step.

| Real box | Shows | Type | New real | Shows | Right edge |
|---|---|---|---|---|---|
| x 10, w 50 | X 10, W 50 | W 50.1 | w 50.1 | W 51 | faint (see below) |
| x 10, w 50.1 | W 51 | W 51.9 | w 51 | W 51 | solid again |
| x 10, w 50 | W 50 | W 50.5 | w 50.5 | W 51 | half-covered |
| x 10, w 50.5 | W 51 | W 51.5 | w 51 | W 51 | solid again |
| x 10, w 40.4 | W 41 | W 45 | w 44.4 | W 45 | same look as before |
| x 10.5, w 20 | X 10, W 21 | X 11 | x 11.5 | X 11, W 21 | same look, moved 1 |

Typed values apply on Enter; dragging a field changes by whole pixels.

A typed fraction shows in **bitmaps and symbols** too, resampled as with Ctrl (below). X and Y typed
for a bitmap were rounded to whole pixels until 2026-12-24 (the user's report); W and H never were.

**Fill edges come in quarter pixels.** Path fills are anti-aliased with 4 x 4 samples per pixel
(`firecraft_raster::path::fill_polygons`, unchanged since FireCraft's first version and not
measured against Fireworks MX), so a right edge at 50.1 draws no partial pixel yet (50.25 draws
25%, 50.5 50%, 50.9 a full one) even though W shows 51. Whether Fireworks MX draws exact
coverage there is still to be measured.

## Scale, Skew and Distort tools: straight lines

A perfectly horizontal or vertical line has a box without height or width. Measured in Fireworks CS6 on
2026-12-20 with a line from 100,100 to 200,100 and a 4-pixel stroke:

* **Rotate** works, from anywhere off the handles (there is no inside to move it by).
* **Scale**: dragging an end changes the length only (by 50, 30: to 250,100), and the stroke by the square
  root of it (4 to 5). The handles in the middle are under the pivot, which can be moved.
* **Skew**: an end goes to the line's side (by 0, 30: to 200,130). **Distort**: anywhere.
* Property inspector W scales the length. (CS6 makes the stroke thicker for a height typed there;
  FireCraft leaves the line as it is.)

FireCraft does the same (`transform_tool::Line`); a moved pivot snaps to the line's ends and middle.

## Scale, Skew and Distort tools: whole pixels

As in Fireworks MX, a Scale tool resize goes by whole pixels: the box sides a handle drags move
a whole number of pixels, so an upright rectangle path on the pixel grid stays crisp instead of
gaining soft edges from a sub-pixel size, and one at a sub-pixel place keeps the same look (its
width or height changes by whole pixels; the user's expectation, 2026-11-24). Dragging inside the
box (any of the three tools) moves by whole pixels. **Holding Ctrl** gives the sub-pixel resize or
move instead (FireCraft's addition, the user's request, 2026-11-24; Ctrl is also the pivot's
"no snapping" key). A turned or slanted box can't sit on the grid and follows the pointer; Skew
and Distort handles and rotation aren't snapped.

With objects selected, the three tools show the objects' Property inspector, as Fireworks MX does;
W, H, X and Y follow the box while a handle or the box is dragged
(`transform_tool::dragged_bounds`, exact even when slow objects are previewed as a warped picture).
The tools' keys moved to their Tools panel tooltips.

While dragging, objects that render quickly are transformed for real at each step; slower ones
(over 30 ms to draw, effects included: a large rectangle with a Blur in a debug build) are shown as
a picture of their look, warped, and transformed for real on release. That picture is drawn in the
object's place (`Element::preview`, never saved): the object stays what it is, so the Layers panel
and Property inspector keep showing "Rectangle" (until 2026-11-24 the picture replaced the object
as a bitmap during the drag). A time just over the limit is measured twice and the faster counts;
`FIRECRAFT_PROFILE=1` logs which preview a drag uses and the time. With nothing selected the inspector shows the
tool's instructions.

## Rectangle and Ellipse tools: whole pixels

A drawn rectangle or ellipse has its corners on the pixel grid lines nearest the press and release
points, and the drag outline shows it there; holding **Ctrl** once the drag has begun draws it
exactly where the pointer is (Ctrl held before the press gives the Pointer instead), sub-pixel (as with the Scale tool). Note that the default stroke, Fireworks' Pencil "1-Pixel
Anti-Aliased", centred on a grid line covers half of the pixels each side of it; "1-Pixel Hard"
draws it crisp.

## Colour pop-up

Every colour box (Tools panel stroke and fill, the Property inspector's tool options, a
selected path's fill and stroke, the canvas colour, effect and plug-in colours, the Canvas Color
and New Document dialogs) opens Fireworks CS's colour pop-up, as
re-created by FirePixel (`crates/ui-egui/src/fpui/color_picker.rs`): a 21 x 15 swatch grid, a
preview, HEX and RGB fields with copy buttons, opacity with a drop-down slider (fill and stroke
colours only: Fireworks CS6's pop-up has none for effect colours, the canvas or dialogs; a drop
shadow's opacity is its own field, as in Fireworks), None (and, for
fills and strokes, kind/placement buttons), and the colour-wheel dialog. The eyedropper is on as
soon as it opens: the preview follows the colour under the pointer anywhere in FireCraft's
window, and a click there takes it (clicks outside the window don't pick a colour). Esc cancels,
Enter applies typed values. Gradient/pattern fills and stroke placement buttons are shown but
not yet active.

## Stroke controls

The Property inspector shows Fireworks CS's stroke controls (FirePixel's layout,
`crates/ui-egui/src/stroke_panel.rs`), for the selected paths and for new strokes (shape and pen
tools): the colour box (its footer sets the stroke position for a selection), the tip size,
the stroke category menu (None, Fireworks' 12 categories with their 54 presets, Stroke
Options...), the inside/centred/outside buttons, the edge preview and the edge softness.
Choosing a category keeps the stroke's colour, size and position, as Fireworks does; dragging
the size or softness is one undo step. Strokes draw with Fireworks' brush engine
([strokes.md](strokes.md)). The third row is the stroke's **texture** (Fireworks' textures when
its folder is found, FireCraft's built-in ones, those in the document, Other... for a PNG or GIF)
and its amount; edge texture is in Edit Stroke. See [strokes.md](strokes.md#textures).

**Stroke Options...** (end of the category menu) opens Edit Stroke (after FirePixel's
`brush_edit.rs`): Options (ink amount, spacing and flow for natural brushes, build-up, texture,
edge texture, edge effect, tips, tip spacing and variation for several tips, dashes with on/off
lengths), Shape (tip preview, square, size, edge, aspect, angle) and Sensitivity (each stroke
property's dependence on pressure, speed, horizontal and vertical direction and randomness),
with a sample stroke drawn by the brush engine. OK applies it to the selected strokes (one undo
step) or, with nothing selected or from the tool options, to new strokes; the dialog never
changes the brush type (natural/simple), as in Fireworks.
