# Layers

## The Layers panel's options menu

Fireworks MX's Layers panel has an options menu at the right end of its title bar: New Image |
New Layer..., Duplicate Layer..., Share This Layer, Single Layer Editing, Delete Layer | Flatten
Selection, Merge Down | Hide All, Show All, Lock All, Unlock All | Add Mask, Edit Mask, Disable
Mask, Delete Mask | Thumbnail Options... | Help, Group Layers with ▸, Rename Panel Group..., Close
Panel Group (seen 2026-12-06).

FireCraft has the same button (`menus::layers_options`; the Modern themes' panel titles have no
open/close arrow, as in Fireworks CS6, so it is the only icon there) and the same items up to Thumbnail Options (the panel-group items are left out: its dock
works differently). Working: New Image (the panel's New Bitmap Image), New Layer (no dialog yet,
as the panel's New Layer button), New Sublayer ([below](#sublayers); Fireworks CS's), Share This Layer, Delete Layer, Flatten Selection, Merge Down and Add
Mask (as the panel's Add Mask button), and Duplicate Layer ([below](#duplicate-layer)); the others
are disabled until built.

**Right-click.** In Fireworks CS6 a right-click on any row of the Layers panel picks it, as a click
does, and opens the same menu (seen 2026-12-19; Fireworks MX has no such menu). FireCraft does the
same for layers, sublayers and objects; a masked object opens its mask's menu instead.

In a document with several pages the menu also has Fireworks CS6's items for
[pages](pages.md): Add Master Page Layer, Share Layer To Pages, Share Layer To All Pages, Exclude and
Detach Shared Layer.

## Sublayers

Fireworks CS has layers inside layers; Fireworks MX doesn't. Measured in Fireworks CS6 on
2026-12-19 by script (`tools/fwcs6-oracle`), how they are stored in
[fireworks-png.md](../fireworks-png.md#sublayers):

* **New Sub Layer** makes an empty one at the top of the current layer or sublayer, names it like a
  layer (the next "Layer n") and makes it current. New objects go on top of the current one. New
  Layer makes a layer, also while a sublayer is current.
* A sublayer's **eye and lock are its own**: hiding or locking what it is in and showing or
  unlocking that again leaves a sublayer inside as it was.
* Drawing while a **locked** sublayer is current puts the object in the layer it is in.
* **Deleting** one deletes everything in it; what it was in becomes current.
* **Arrange** moves objects within their sublayer.
* **Group** across sublayers puts the group in the topmost object's.

FireCraft does the same. In the Layers panel a sublayer has a layer's row, indented, with its own
eye, lock and open/close arrow; a click on its folder or name, or anywhere to the right of them, makes it current, a double-click renames it, and the New Sublayer
button, Edit > Insert and the options menu make one (not on the Web Layer). As for layers, the eye
and the lock are no undo steps. An object under a hidden or locked sublayer shows its own eye and
lock and keeps them; picking a hidden object in the panel shows the sublayers that hide it.

Dragging moves objects into and out of sublayers, and a sublayer (with what is in it) anywhere in a
layer or another sublayer, but not into itself. The line shows where, starting further right inside
a sublayer. On a sublayer's row, the top edge drops above it, the middle into it, and the bottom
edge below it if it is closed or empty.

Each frame has its own sublayers; sharing a layer across frames keeps the current frame's, and
unsharing it to all frames copies them. Flatten Layers leaves none.

**A layer into another, and back.** Dragging a layer onto the middle of another layer's or a
sublayer's row (framed while the pointer is there) makes it a sublayer at the top of it; dragging a
sublayer to the top edge of a layer's row, the bottom edge of a closed or empty one's, or just below
the list makes it a layer there. Both take everything along, with their name, eye, lock and
sublayers. In Fireworks CS6 (`dom.reorderLayer`, 2026-12-19) a sublayer that becomes a layer has its
objects in the frame it was in, the same here. A layer moved into another, though, **loses its
objects in the other frames** in CS6, since a sublayer is in one frame. FireCraft keeps them: each
frame with objects gets a sublayer of its own (every frame, from a layer shared across frames). A
layer with objects in several frames can't go into a shared layer, which has one place for them.

**A sublayer can't be shared across frames.** Fireworks CS6 grays Share Layer To States for one.
Its script (`dom.setLayerSharing`) marks one as shared, but the other frames still don't draw or
list it, and neither does FireCraft. Sharing the layer it is in shares it too.

## Duplicate Layer

Measured on 2026-12-19 with Fireworks MX's dialog and scripts in MX and CS6 (`dom.duplicateLayer`).
The options menu's **Duplicate Layer...** copies the current layer (in CS6 also the current
sublayer), with everything in it:

* The dialog asks for a **Number** and where: At the top, Before current layer (above it), **After
  current layer** (below it, how it opens) or At the bottom. For a sublayer, top and bottom are those
  of what it is in.
* **Names** count on: "Two" gives "Two 1", "Two 2"; "Layer 1" gives "Layer 2", or the next number no
  layer has. Sublayers in the copy are renamed the same way.
* Several copies go together, the first lowest. In MX the first is current, in CS6 the last.
* The copies of selected objects are selected, the originals no longer.

FireCraft does the same, with MX's first copy current. Copied objects lose their parameters, like
other copies.

## Delete Selection

The trash button of the Layers panel is **Delete Selection** in Fireworks MX and CS6 (its tooltip in
MX). Measured on 2026-12-19 by clicking it in both, which do the same except where noted:

* **Objects selected**: deletes them, in whatever layers they are; the layers stay, also when
  left empty.
* **Pixels selected**: deletes the whole bitmap, not the pixels (the Delete key clears those).
* **A mask selected** (CS6; not tried in MX): asks whether to apply the mask first (Discard, Cancel,
  Apply).
* **Nothing selected**: deletes the current layer, or in CS6 the current sublayer with everything in
  it. The only layer isn't deleted: MX empties it, CS6 puts a new empty one in its place.
* **The Web Layer current**, nothing selected: the notice [below](#the-web-layer).

FireCraft does the same, emptying the only layer as MX does. With a marquee on the empty canvas and
nothing selected it does nothing. Delete Layer in the options menu always deletes the layer.

## Open and close arrows

Every row of FireCraft's Layers panel that opens has the same arrow: layers, sublayers, groups and
masked objects (the user's choice, 2026-12-19; Fireworks MX has +/- buttons on layers and doesn't
list what is in groups). A layer's or sublayer's folder tells it from a group, which has a thumbnail.
The New Layer, New Sublayer and New Bitmap Image buttons are what they make (that folder, a
checkered picture) in gray with a plus at the lower right.

## Share Across Frames

A layer shared across frames shows the same objects in every frame (Fireworks keeps one cell for
it). Measured in Fireworks MX on 2026-12-06 with `frames.png` from
`crates/ui-egui/examples/merge_doc.rs` (three frames; Layer 1 with a different rectangle in
frames 1 and 2 and none in frame 3, Layer 2 and Layer 4 shared), from the options menu, the
results read with JSF:

* **Share This Layer** is a check item for the current layer: checked when it is shared.
* **Sharing** asks first: *Sharing layer "Layer 1" will delete any objects on that layer in
  frames other than the current frame. OK to proceed?* (OK, Cancel). OK keeps the current frame's
  objects, now in every frame (Layer 1 from frame 1: its frame-1 rectangle in all three frames,
  frame 2's gone). It asks whenever the document has more than one frame, even when the
  other frames are empty (Layer 2 unshared to frame 1 only, then shared again). Cancel changes
  nothing.
* **Unsharing** asks *Copy shared data from "Layer 2" to the current frame or to all frames?*
  (Current, All; no Cancel). Current leaves the objects in the current frame only, the other
  frames empty; All copies them into every frame.
* **With a single frame neither question is asked** (the user noticed it with circles_hi.png;
  measured with the one-frame `layers.png`: Layer 1 shared, then unshared, without a word).
  Both are still undo steps.
* Both are one undo step, **"Layer Options"** (Fireworks MX's Layer Options dialog has the same
  setting as a checkbox), and Fireworks MX deselects everything.
* A shared layer's row shows a film-strip icon at its right end (the Web Layer's too).
* The Web Layer's menu shows the item checked; unchecking it shows the Web Layer notice
  ([below](#the-web-layer)) and changes nothing.

FireCraft (`DocState::share_layer`, `DocState::unshare_layer`) does the same, with the same
questions, except:

* the **selection stays** (the selected objects are in the current frame, which keeps them;
  in line with hiding, which in FireCraft deselects only what it hides,
  [objects.md](objects.md#hidden-objects));
* **Escape** cancels the unshare question too.

Fireworks MX's Layer Options dialog (double-clicking a layer) isn't built; FireCraft's
double-click renames the layer in place. Showing or hiding a layer in some frames only has no UI
yet (it is read and saved).

## The Web Layer

The Web Layer holds slices and hotspots; Fireworks keeps exactly one, on top, shared across
frames. Fireworks MX (2026-12-06, the user found it; measured with `frames.png`): unchecking
Share This Layer, Delete Layer and Duplicate Layer... in the options menu, and double-clicking
its name, all show the same notice and change
nothing: *The Web Layer contains hotspot and slice objects. It cannot be renamed, unshared,
duplicated or deleted.* with a **Don't show again** box and OK. Once Don't show again is ticked,
those actions silently do nothing, all four of them (one setting: `DisableNotice 3132` in
Fireworks MX's preferences file).

FireCraft shows the same notice for Share This Layer and Delete Layer in the options menu, the
panel's Delete Selection button and a double-click on the name (Duplicate Layer isn't built), with
Don't show again kept in its preferences (`web_layer_notice`). Enter or Escape closes it as OK.

Measured 2026-12-10 (`crates/io/examples/web_layer_probe.rs` and `tools/fwmx-oracle/fw_inspect.sh`):
Fireworks keeps the Web Layer on top whatever its place in the file. Fireworks CS6 stores it first
in `LYLv` (psLiveFX_cs6.png: Web Layer, one, Layer 1), Fireworks MX last (circleBlur.png), and
both show it on top (the user checked CS6; Fireworks MX lists a file stored CS6's way with the
Web Layer on top, the other layers in their order). FireCraft used to take the stored order as
is, showing a CS6 file's Web Layer at the bottom, where layer moves then went wrong. Fireworks MX
refuses
a file with an ordinary object on the Web Layer (error -2147216341, a plain rectangle being
enough). FireCraft opens files the same way (`normalize_web_layer`): the Web Layer goes on top,
and ordinary objects found on it (an earlier FireCraft let them be dragged there) move to a
normal layer "From Web Layer" in its old place, so nothing looks different and Fireworks MX opens
the file again (psLiveFX_cs6_fc.png, checked). Fireworks CS6 opens such a file, but treats the
ordinary object as one of the Web Layer's: it can't be dragged off it, and Cut or Copy then
Paste puts it back on a Web Layer, also in a new document (the user's test, 2026-12-11). The Layers panel won't drop ordinary objects on
the Web Layer, nor web objects off it (no drop line there); drawing and pasting already go to a
normal layer when the Web Layer is current.

A Bitmap symbol's Painting layer in the Symbol Editor (FireCraft) has rules like these:
[symbols.md](symbols.md#the-painting-layer-in-the-symbol-editor).

