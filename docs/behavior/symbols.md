# Symbols

Measured with Fireworks MX (`dom.convertToSymbol` on test shapes, then the saved tree; see
`docs/fireworks-png.md` for the node layout).

* **Convert to Symbol** (F8) centres the content on the symbol's origin: a 50x40 rectangle at
  (10, 10) is stored as -25..25 x -20..20 and its instance's matrix translates by (35, 30). The
  instance takes the place of the topmost converted object. FireCraft rounds the centre to whole
  pixels so bitmaps stay sharp.
* **Types** (`MSYi`): Graphic (absent), Button (1; four frames: Up, Over, Down, Over While Down;
  instances show Up), Animation (2; instances play along with the document's frames).
* **Symbol Properties** (Fireworks' dialog): name, type, and 9-slice guides, in Convert to Symbol and
  with **Properties...** in the Library for a symbol there is; one undo step, and an open Symbol Editor
  follows. Nothing in the symbol is lost by it. A symbol made a Button gets the states it lacks,
  empty: Fireworks MX's Convert to Symbol puts the objects in Up only (measured 2026-12-30; it also draws the
  active area's slice on the symbol's Web Layer, which FireCraft doesn't yet), and the user knows its type change to work
  the same. (Until then FireCraft copied Up to all four; Fireworks has a "copy from Up" button for
  that.) A Button made something else loses the empty states at its end, or its instances would vanish
  in some of the document's frames.
* New symbols get the node Fireworks writes for them (`LUTs`, grid/guides, `ATSb` 1 ...); new
  instances `XFMi` 0, `ANNi` = frame count, `ANXf`/`ANYf` 0, `ASCf` 100.
* **Symbols of symbols**: an instance's outline (the dotted box, Scale/Skew/Distort handles,
  9-slice) comes from its symbol's content bounds, which count nested instances (innermost
  first, also after editing a nested symbol). Until 2026-11-05 a symbol made only of other
  symbols' instances had no bounds, so its instances (mechscene2.png's floor, Symbol 3) could be
  dragged but showed no outline and couldn't be transformed.
* **A symbol can't contain itself** (Fireworks MX, checked by the user and in
  mechscene2_loop.png):
  * Dragging a symbol from the Library into a Symbol Editor where it would end up inside itself
    (directly, or because it contains the edited symbol) is refused with Fireworks' message
    "Could not drag and drop. Although symbols may contain other symbols, a symbol can not
    contain a copy of itself."
  * Pasting such an instance works, but the clipboard's symbols that lead back to the edited
    symbol come in as copies (same names, new ids, contents as they were copied): pasting
    Symbol 3 into Symbol 2 (which Symbol 3 is made of) adds a second "Symbol 3" made of a second
    "Symbol 2".
  * A file whose symbols do contain each other draws each such symbol once per chain instead of
    recursing (before 2026-11-05 FireCraft froze: about 12^16 drawings).
* **Break Apart** replaces an instance with the symbol's objects as the instance shows them; the
  symbol stays in the Library.

## 9-slice symbols (Fireworks CS)

In the Symbol Editor the guides come last for the pointer (FireCraft's choice): tools, handles and objects get the
press. A guide can be grabbed on empty canvas with the Pointer or Select Behind, or near the view's edge with any tool.

A symbol's `NGSv` holds its 9-slice guides: `NGLb` (locked), `NGKi` (colour) and four `NGCf`,
top y, bottom y, left x, right x in symbol space (`9slicesymbol*.png`: -44, 50, -166, 161 for
content -236..235 x -149..148), plus `NGMv`/`NGVv`. An instance maps the symbol's objects
through the slices: corners keep their size, the edge strips stretch one way, the middle both
ways, each object (bitmap, text image, path) by its position.
The slices use the instance's stretch along the symbol's own width and height (the mean
length of opposite sides of its transformed box over the symbol's size); the rest of the
transform (rotation, skew, flip, perspective) applies on top, so a 9-slice instance keeps its
slices under every transform. Instances smaller than the corners scale plainly.

FireCraft writes `NGSv` the way Fireworks CS does (after `GDSv`; `NGLb` 0, `NGKi` ff0000ff,
the four `NGCf`, the symbol's size `NGMv`, the view it was edited in `NGVv`), so 9-slice symbols made or edited in FireCraft keep
their guides for CS, while Fireworks MX opens the file normally and scales them plainly
(checked: MX opens a FireCraft file with a 9-slice symbol; a CS file's `NGSv` survives a
FireCraft save unchanged). Guides are enabled in Convert to Symbol or the Library and moved
by dragging them in the Symbol Editor.
That is *Perspective symbols: Pixel correct* (the user's choice: as if the symbol were flattened first).
Since 2026-12-31 that goes for symbols inside the symbol too, however deep, in groups and masks (they kept their size
and place before), and lines and curves that cross a guide are cut there, so a slanted edge bends at the guide as
in a picture. (The 9-slice Scaling tool still only moves the points a path has.)
With **Classic**, how files from Fireworks open, 9-slice instances are drawn as Fireworks CS draws them
(`crates/doc/src/nine_classic.rs`; measured in CS6 on 2026-12-20 with `9slicesymbol.png` and 49 variants
of it at sizes from 50% to 300%: every path, bitmap and digit within 2 pixels):

* **Paths** are mapped point by point, as above, and cut where they cross a guide (2026-12-31). The symbol's size
  doesn't count its text (`NGMv`). (Not matched: a curve with a point of its own exactly on a guide is up to 9 pixels
  slimmer beside it in CS6.)
* **Symbols in the symbol** (2026-12-31, `crates/engine/examples/nine_nested_probe.rs`: paths, bitmaps, text, scaled,
  turned, and 9-slice ones, in 9 places at 4 sizes): one directly in it is sliced as if its objects, placed as it
  places them, were in the symbol itself. One inside a group or another symbol is scaled as the whole symbol
  is, in a corner too.
* If an instance **grew from an edge** (one edge is within a pixel of where it was when the symbol was
  placed, `ATMv`), the middle's stretch on that axis takes in the strip at that edge: the middle runs
  from the edge itself to the other guide. What is in the strip stays as it is. Not when shrinking, nor
  turned or flipped.
* Smaller than its corners on either axis, the symbol is scaled plainly on both.
* **Text** keeps its size and only moves. One in a corner keeps its distance to the corner's sides (one
  reaching over the lower guide: only sideways). Any other is placed by scaling its origin, its first
  line's start one font size above the baseline. An instance narrower than its symbol doesn't show those
  at all, and one whose stored picture reaches the symbol's left or top edge goes to that corner (the
  "2" in `9slicesymbol.png`). On an axis that isn't stretched, every strip counts as a corner's.
* **Bitmaps** (measured again on 2026-12-30 with 50 placements of one, enlarged and shrunk: 48 are the
  same picture within 12 levels, two in an upper corner are a pixel lower in CS6) keep their size in a
  corner. Elsewhere a bitmap's box is scaled as the whole symbol is, and the bitmap is sliced within that
  box: what is past a guide keeps its size. One along an edge doesn't grow across it (it stays at its
  outer side), and shrunk it is scaled plainly on both axes. Boxes are on whole pixels: the start rounded,
  the size rounded up. (Not matched: at a fractional position CS6 draws such a bitmap half a pixel further up and to
  the left, softened; paths are the same there.)
* **Masks**, bitmaps and paths, are sliced only over a lone path or symbol (one sliced as above). Over anything else (a bitmap, two objects, a group) the
  mask is scaled as the whole symbol is, while what is behind it is sliced. (Not matched: over a lone
  bitmap that isn't in the middle, CS6 leaves the mask unscaled. And a lone text behind a bitmap mask isn't
  drawn at all, 2026-12-31: so CS6 doesn't show a 9-slice symbol's text once any of it is erased in FireCraft, unless
  there is a bitmap with it. The file is fine: FireCraft shows it, and so does CS6 without the guides.)

CS6 takes the symbol's size from the file (`NGMv`). Until 2026-12-30 FireCraft left `NGMv` and `NGVv` empty, and
CS6 then moved bitmaps along the edges and in the corners elsewhere, some of them 19,000 pixels away.
Any view will do. FireCraft fills in what is missing when it saves, and `ATMv` too.

Not matched: text of more than one character in an instance narrower than its symbol (CS6 shows the characters that
fit, "H" of "H4"; FireCraft none), and a bitmap along the upper edge of an instance narrower than its corners but
taller than its symbol (CS6 keeps its height).

Not measured: several lines of text, text turned or scaled in its symbol, and paths across a guide in an instance
that grew from an edge.

Where CS placed an instance (`ATMv`, [fireworks-png.md](../fireworks-png.md)) goes along when FireCraft
moves it: before 2026-12-20 it stayed, and CS6 stretched a moved 9-slice symbol's bitmap differently.

**Strong perspectives** (2026-12-31): a corner near the horizon, a transparent one too, makes an instance's box
enormous (4569 x 15556 for a shape 220 pixels wide, circles_hi_bs3_rot2_fc.png). FireCraft draws where there are pixels
(`Element::warped_pixels_box`), and what is still too big to keep as it shows. The Symbol Editor's canvas goes by the
same, takes in at most 8000 pixels of a symbol each way, and leaves less room around a large one (64 million pixels in
all, at least 500 on each side).

Opening a symbol: double-clicking an instance with the Pointer (or Select Behind), or with the
Subselection tool (as in Fireworks MX), which reaches an instance inside groups and masks: a
selected instance under the pointer first (chosen in the Layers panel, inside a mask too; a
masked instance counts as its symbol), else the instance under the pointer, however deep, opens
in the Symbol Editor.

## Shrunk instances (2026-12-06)

An instance whose matrix shrinks its symbol's bitmaps is drawn averaged, not sampled: each
output pixel weighs every source pixel under it, with a cubic stretched over its footprint
(`transform_image_with` in crates/raster/src/transform.rs; the same for the Scale tool and
Numeric Transform). Before this, FireCraft took one 2 x 2 (bilinear) sample per pixel, and
bolBadge.png's badge (a 733 x 733 bitmap at 20.8%) came out jagged where Fireworks MX's is smooth.
Instances resample with Preferences > Editing > Interpolation (Bicubic by default; bilinear
always before 2026-12-06), as Fireworks MX draws them with its preference (below).

**Scaling without a turn, Bicubic: measured** (2026-12-24, `crates/engine/examples/shrink_probe.rs`
drawn in Fireworks MX, scales 0.25 to 1.3; `stretch` in crates/raster/src/transform.rs):

* The bitmap is stretched to a **whole number of pixels**, its size rounded up (96 px at 0.9: 87),
  and put on the **whole pixel nearest** its place. The fraction of the instance's position
  changes nothing else: 0.9 at x 75 and at 220.3 give the same pixels.
* The first pixel's center lands on the first one's and the last one's on the last one's: output
  pixel i takes source position i x (N - 1) / (n - 1), not what the matrix says.
* The kernel is a **Keys cubic with a = -1**, widened by that step when shrinking, plain when
  enlarging. Past the edge its weight goes to the pixels there are, so edges stay opaque.
* **Across first, then down, in whole levels**, color weighted by alpha in each pass. So negative
  side lobes end at 0 between the passes.
* Colors come out exact or 1 level off (a handful of pixels more), alpha exact on
  81-100% of a shape's pixels and mostly 1-2 off on the rest (up to 5 at 0.25). Which pixels
  show at all matches but for one pixel in a few thousand.

Before this FireCraft placed the bitmap by its matrix and let two negative lobes multiply to
alpha 1-6 off slanted edges. Hardly visible, until a Glow of width 0 made those pixels solid:
black specks around the robots of mechscene2_loop2.png.

Only instances: a bitmap moved or scaled itself keeps the exact place and size asked for (Ctrl's
[sub-pixel moves](objects.md)).

**Turned, slanted and flipped instances** (Bicubic; `turn_probe.rs`, re-saved in Fireworks MX,
2026-12-24; `turn` in transform.rs) take two steps:

* **Scaled first, upright, evenly**, as above, by the square root of how much the matrix grows the
  area, to whole pixels rounded up. From 0.95 up to 1.05 this step is skipped.
* **Then turned** (and slanted, flipped, scaled the rest of the way) with the plain kernel, Keys
  a = -1 over 4 x 4 pixels, both ways at once. Nothing is dropped between the directions, so two negative
  side lobes do multiply to faint pixels off slanted edges here: Fireworks' dots in a Glow of width 0,
  on a turned symbol and not on an upright one.
* The box around it goes on the nearest whole pixel (its size rounded up), and that is what X, Y,
  W and H show: the robot of mechscene2_loop2.png turned 45 degrees is at 59, 34 and 151 x 151.

99.6-100% of the pixels come out within 2 levels, for 12 turns, 12 slants and flips and 12 scales near 1;
three slanted or flipped shapes 96-98%: an edge row of alpha 1 in Fireworks that is 0 here. Half turns,
quarter turns and flips by whole pixels without scaling copy the pixels.

**An instance the user moved off whole pixels** (the same Ctrl moves; the user's request,
2026-12-24) shows the fraction in its bitmaps: they are scaled as above, then the result is moved by
the fraction. The fraction in an instance's matrix can't tell: of 420 instances in the reference
files 98 have one, nearly all from scaling (134.95 for a robot at 90%), and Fireworks MX draws all of
them on whole pixels. So FireCraft remembers the matrix from before such a move (`Placing::Moved` in
crates/doc/src/element.rs) and saves the fraction as its own `FCXf` / `FCYf`. Moves that add up to
whole pixels are crisp again.

**An instance the user gave a sub-pixel size** (Ctrl on a Scale tool handle, or a W or H typed with a
fraction; the user's request, 2026-12-24) draws its bitmaps at exactly the matrix's place and size,
pixel for pixel as a bitmap resized the same way (`Placing::Exact`, saved as `FCEb`). It stays so when
moved or resized later, and so does one resized while at a sub-pixel place: an ordinary resize goes
by whole pixels and keeps a sub-pixel edge's look, as for other objects. Two rules make half a pixel
twice the same as a whole one (the user's mechSubpixel_fc.png, 2026-12-24):

* **The fraction counts from the box the symbol is drawn in**, not its matrix's. A 103 pixel bitmap
  at 90% is 92.7 wide and drawn 93: W 93.5 makes it 93.5 (it was 93.2, and its hidden height of 120.6
  turned the top and bottom soft too). `DocState::to_drawn_box`; symbols of bitmaps only, as paths
  are drawn at their fractions anyway.
* **A symbol whose box covers whole pixels again is drawn Fireworks' way**, every bitmap in it.

Drawing at an exact size also leaves nothing off slanted edges now (the faint pixels described above;
a Glow of width 0 showed them as black dots), for bitmaps resized themselves too: what the kernel
leaves below zero after the first pass counts as nothing.

**The box a symbol shows** (X, Y, W and H, the dotted box) is the one it is drawn in, as in Fireworks
MX (measured on mechscene2_loop2.png, 2026-12-24): the robot at 88.15, 48.7, 92.7 x 120.6, is at 88, 49
and 93 x 121 there. FireCraft showed the pixels its matrix's box touches, 88, 48 and 93 x 122
(`DocState::drawn_box`; symbols of bitmaps only, and groups holding some).

**Turned and turned back**, a symbol is as it was, in Fireworks MX and here. Float noise left a tilt of
1e-16, enough to count as turned and be drawn the other way; `Affine::tidied` drops it (texts too).

Fireworks writes none of these fields, so its files are drawn its way.

Not measured: instances in perspective, the other Interpolation settings, and bitmaps scaled or
turned themselves.

* **The Interpolation preference decides, and the file doesn't record it.** Fireworks MX draws
  instances with Preferences > Interpolation as it is when the document is opened (a change
  shows after reopening: drawings are cached), and nothing in the PNG says which was used
  (the instance's `XFMi` is 0 in both files; it is 1 only in some button documents). Only the
  stored flat image shows it. mechscene2.png (a Game Boy Advance animation, the user, 2026-12-06)
  was saved with Nearest Neighbor: re-saved in Fireworks MX with `EditTransformMode` 4 in
  "Fireworks MX Preferences.txt" it came out identical to the stored image (0 pixels differ;
  1, Bicubic, the default: 6,713; 2: 4,262; 3: 7,261; 0 acts as 1), and FireCraft drawing its
  instances Nearest Neighbor scores 96.0% (Bicubic 92.4%). So 1 = Bicubic and 4 = Nearest
  Neighbor; 2 and 3 are presumably Bilinear and Soft, in the dialog's order. FireCraft draws
  instances with its Interpolation preference too (`Document::interpolation`, set from the
  preference; a change redraws at once, where Fireworks MX needs the document reopened). For
  parity tests, see [parity.md](../parity.md#interpolation-of-symbol-instances).
* **FireCraft saves it per instance** (the user's request, 2026-12-07): each instance is written
  with the Interpolation it is drawn with, FireCraft's own `FCIi` on its `ALSv` node (its own
  setting, else the document's), so a FireCraft file reopens looking as saved whatever the
  preferences there. An instance without one (every instance in Fireworks' files, or after
  Fireworks re-saves a FireCraft file: it drops the field) follows the enclosing instance's
  setting, else the preference. A per-instance dropdown is on the roadmap
  ([roadmap.md](../roadmap.md#lowest-priority)).

## Where FireCraft differs from Fireworks MX

* The Symbol Editor (a document window, as in MX) updates the document and its instances live,
  not only when it closes.
* It has a **Done** button (from Fireworks CS) that closes it and returns to the document, or
  to the Symbol Editor it was opened from.
* **Color math, Perspective symbols and Text** are the document's: its Symbol Editors show and use the
  same, and changing one there changes the document (undone in the document's window).
* **Undo** (FireCraft): editing in a Symbol Editor is undone in that window, a drag of a 9-slice guide too
  (one "Move 9-slice Guide" step). The document's own
  undo and redo steps keep the symbol as edited (`set_symbol_content_with` writes the edited
  layers, frames and guides into them), so undoing a Break Apart made before the edit brings back
  an instance showing the edited symbol. Changes the document itself made to the symbol (its
  name in the Library, say) still undo with the document. Fireworks MX has the bug this avoids
  (seen by the user, 2026-12-08): after Break Apart, editing the symbol and coming back, the
  document's undo (twice: MX adds an "Edit Symbol" step for returning to the document, after
  "Break Links") brings back the instance with the symbol as it was before the edit. MX only
  shows it after switching windows, since its Symbol Editor doesn't update the document live.
* **Nested symbols**: a symbol opened from inside another Symbol Editor (Symbol 2 from Symbol 3
  in mechscene2.png) still belongs to the document: its edits go straight to the document, and
  every open Symbol Editor of that document picks up the changed symbols. (Before 2026-11-05 they
  went only into the outer editor's copy of the Library and were lost on Done.) Symbols made
  inside a Symbol Editor (Convert to Symbol there) join the document's Library.
* **Save** in the Symbol Editor saves the document the symbol belongs to (MX doesn't save from
  the Symbol Editor; with live updates, saving the document is the useful meaning).
* **Dragging from the Library**: a press on a symbol's row selects it, however long it is held; the symbol is
  picked up once the pointer is 8 pixels away and placed only where it is dropped on a canvas. Esc lets go of it.
* The Pointer picks a symbol instance where its content is (its distorted shape), not
  anywhere inside its dotted bounding rectangle as Fireworks does. Kept deliberately; noted in
  case it matters later (e.g. clicking a heavily distorted instance near its corners).
* 9-slice symbols keep their slices when skewed, distorted or put in perspective. Fireworks CS
  asks whether to remove the 9-slice scaling for those transforms (and for the 9-slice tool);
  FireCraft doesn't need to.
* Fireworks CS5 hangs opening a file with a skewed or perspective 9-slice instance (CS never
  makes one). For a symbol with such an instance FireCraft writes the guides in its own `FNGv`
  node instead of `NGSv`: CS5 then opens the file with 9-slice unchecked for that symbol
  (confirmed in CS5), and FireCraft reads the guides back. If CS5 re-saves the file the guides
  are lost; enabling 9-slice again in FireCraft puts them at the thirds.

**Text in scaled and turned instances** is drawn again through the instance's matrix, as in Fireworks MX, so it
is sharp at any size; before, its stored picture was resampled (blurred at 150%). When one of its fonts isn't here
the picture is still used, and so it is for an instance that is only moved. The letters are
filled as paths, within 13 pixels a word of Fireworks MX's on Windows (text.md, "Transformed text").

**Perspective instances.** A per-document setting, *Perspective symbols* in the Property inspector and in
Preferences for new documents, like Color math: *Pixel correct* or *Classic* (as Fireworks MX draws them). Files
from Fireworks open as Classic, so they look as saved; FireCraft files keep what they were saved with (`FCPi` 1 =
Pixel correct).

For 9-slice symbols the setting decides whether their text stretches: [above](#9-slice-symbols-fireworks-cs).

*Pixel correct* warps the symbol as a whole, in true perspective. Symbols of plain paths are drawn at the size
they're seen (up to 32x, within a pixel budget) and averaged over each pixel where the perspective compresses them, so an enlarged symbol
resolves detail. Their effects are enlarged with them, including blurs, shadows, glows and bevels, so a 10-pixel
bevel on a 20-pixel symbol still covers it at any size. Textures, natural brushes, bitmaps and the plug-in effects
change with scale, so those symbols warp at their own resolution.

*Fireworks MX* transforms each object and its fill handles and fills as usual, then applies effects at canvas
size, so a gradient's bands tighten towards the far side and a 10-pixel bevel stays 10 pixels. Measured on Ripple
and Folds gradients, with Color Fill and Inner Bevel. Strokes keep their width under real perspective but scale
with a plain matrix (measured with Confetti: a perspective term of 0.00001 still scales, 0.0002 doesn't). Only 9-slice guides, not a Fireworks MX feature, keep the warp.
Fill textures aren't mapped: they're laid on the canvas, anchored at its origin, so every object in the
symbol shares one pattern. Measured with mechscene2's floor of 16 tiles with *Line-Horiz 1*: Fireworks MX
draws all the tiles' stripes in one phase, the same with the tiles reordered, or only the first or last kept,
and with the instance moved 1 or 2 pixels down or 1 right. (Elsewhere a texture is anchored to its object
and moves with it.)
Some saved images show the stripes one or two rows off: a stale drawing. Redrawn (every symbol level nudged
and saved again, in Fireworks MX on Windows and under Wine alike), they're anchored at the canvas origin.

## Bitmap symbols (FireCraft, 2026-12-30)

A symbol type of FireCraft's own, for retouching high-resolution art without flattening it: the
painting tools, the pixel selections, the Paint Bucket and Gradient, and Content-Aware Fill and Brush
work on its instances on the canvas. Choose Bitmap in
Convert to Symbol or in the Library's Properties, or check "Bitmap symbol" in the Library for a Graphic
one. Code: `crates/doc/src/retouch.rs`,
`crates/engine/src/symbol_paint.rs` (strokes), `crates/engine/src/symbol_pixels.rs` (the rest).

* **What is kept**: the symbol's own objects are never changed. What is painted is one bitmap above
  them all; what is erased is a mask over them (and is taken out of the paint). Both are at the
  symbol's resolution (the user's choice), so an instance can be resized later, or the symbol used
  at several sizes: exact at 100%, good where the symbol is larger than its place on the canvas.
* **With another type** (2026-12-30, the user's choice) the Painting layer stays in the symbol as it is:
  still shown, drawn, and saved the same way, worked on in the Symbol Editor, and there when it becomes
  a Bitmap symbol again. Only the tools on the canvas leave the symbol alone then
  (`DocState::paints_on_symbol` goes by the type, everything else by `Symbol::has_painting`). A Button's
  or an animation's Painting layer is the same in all its frames. A symbol nothing was painted or erased on
  has no such layer. Either way it is drawn as any other symbol, object by object (`Symbol::is_one_picture`; the
  user's choice), so text and paths stay sharp at any size and only the paint and the mask of the erased area are
  scaled as bitmaps, exactly on the art. Until later on 2026-12-30 a painted one was one picture, like a Bitmap
  symbol, and its text got soft. So changing the type changes edges a little (up to 46 levels in an
  unpainted bitmap at 50%), and enlarged text and paths a lot. In perspective (Pixel correct) a painted symbol of plain paths
  is still drawn at the size it is seen; text there, and in Pixel correct 9-slice symbols, is stretched as pixels, painted on or not.
  Enlarged 8 times (a 600 x 90 text) a redraw takes 0.23 s, as one picture 0.07 s (debug build).
  Fireworks CS6 opened painted symbols saved with each type and drew them all the same. (Until then the work became ordinary layers and masks, which stay in symbols
  changed that way.)
* **Sizes are the canvas'** (the user's choice): a 5 px brush on an instance at 50% paints 10 px wide
  in the symbol. Turned instances are painted under the pointer too.
* **The Pencil's are the symbol's** (2026-12-31, the user's choice too): its line is always one of the symbol's
  pixels wide, with or without Anti-Alias, however the instance is scaled, sliced, or distorted. So it edits single
  pixels, and a 1 px Brush, as wide as a canvas pixel, is something else. On an instance at 50% the line shows half
  a pixel wide, so fainter.
* **Skewed, unevenly scaled, sliced, and distorted instances** (2026-12-30): a tip is round, and as big as
  set, wherever it is on the canvas, so in the symbol it is an ellipse, in a perspective another one
  at every place. The stroke is drawn on a *sheet*, the canvas at 1.5 to 4 times its size, and each
  of the symbol's pixels takes the average of what lies on it (`crates/doc/src/sheet.rs`). A tip
  covers at least about one of the symbol's pixels. (The Pencil needs no sheet.) The Rubber Stamp copies what is
  seen, the same way off on the canvas. Both settings of *Perspective symbols* work, and the
  picture during the stroke is the finished one.
  * Nothing is painted beyond a perspective's horizon, nor next to it: the paint reaches as far as
    three times the picture's depth, and half as near as its nearest corner. An instance that itself
    reaches past the horizon can't be painted on.
* **9-slice scaling** (2026-12-30) works as for other symbols, with the guides turned on in Convert to
  Symbol or the Library and moved in the Symbol Editor, and every tool above works on the sliced
  instances. `crates/doc/src/route.rs` has the way from the symbol's pixels to the canvas (the slices,
  then the rest of the matrix); the instance is drawn along it and strokes go back along it.
  * With *Perspective symbols: Pixel correct* the symbol is sliced as one picture: text in it stretches too.
  * With **Classic** (the user's choice) a stroke is drawn as in Pixel correct, so it follows the pointer, and
    once it is released the instance looks as Fireworks CS6 shows the saved file: the art and the paint are
    each sliced for themselves by [its rules](#9-slice-symbols-fireworks-cs). So paint can move when it is
    released, and what is erased moves too, except over a lone path. The rest of the instance stays as Classic
    shows it during the stroke, so a press moves nothing. It is the same pixels in the symbol:
    the other setting shows them where they were drawn. The bitmap tools (marquee, fill, copy) go by the
    Pixel correct picture. At 100% nothing is sliced and nothing moves. On a skewed or distorted instance
    the sliced symbol is then warped, as other symbols are, but CS shows that one without slices (above).
  * On an upright instance (or one flipped or turned by quarters) the slices lie on whole pixels, so
    the corners keep the symbol's pixels exactly. A slice that shrinks is averaged.
  * Tips are round and as big as set in every slice (drawn on the sheet), also across a guide.
  * **What is painted past the art's edge** goes on with the outer slices, at their size. It doesn't
    count as the symbol's size: the slices, the outline, and the transform handles stay with the art, or
    painting there would move the corners. The same goes for the other types in Pixel correct (until 2026-12-31
    the pixels at the edge were smeared over everything past it). The file says so too (`NGMv`), and Fireworks CS6 goes by that.
* **Which object is painted on**: a selected bitmap, or the one a marquee belongs to, goes first; then
  a selected Bitmap symbol's instance; then the one under the press. A marquee confines the stroke.
* **At 100% a stroke gives the same pixels as on a flat bitmap** (tested within 1 of 255 for the Brush,
  Pencil, Eraser, and Rubber Stamp, with opacity, and for every blend mode but Dissolve, whose grain
  goes by the pixels' places). Over earlier half-transparent work, a few
  pixels can be up to 8 off with the modes that make small steps larger.
* **Blend modes**: the paint gets the blended color at the stroke's opacity, not the finished pixels. For
  example red with Multiply at 50% over (200, 200, 100) is kept as (200, 0, 0) at 50%, which over that
  art looks as it should, (200, 100, 50). If the art changes later, it shows through as far as the
  stroke is see-through, soft edges included; the blended color stays what it was. Every mode but Erase
  is made of these two steps in Fireworks too, so this is exact (`BlendMode::blended`). A layer per
  mode would follow the art fully, but the user found that a hassle. Pixels a mode doesn't change
  aren't painted.
* **The Erase mode and Content-Aware Fill** store what comes out. The art below is erased only where the
  result is see-through; where a pixel only gets fainter, as with Erase, nothing is painted and the art
  is erased, as by the Eraser. If the Painting has an opacity or blend mode of its own (set in the
  Symbol Editor), these first turn it into plain pixels that look the same.
* **Preserve Transparency** (Brush, Pencil, Paint Bucket) only limits where the paint goes: the color at
  the tool's opacity, as without it, on nothing but the picture's pixels. None of the art is copied. On
  see-through pixels (soft edges) the picture must not get more opaque, so there the paint is fainter
  and the art below it is erased as far as the paint takes its place. (Colors there are
  within 2 of a flat bitmap's.)
* **Erasing** takes the paint away and marks the art under it as gone, both at once. The paint is gone
  for good (but for Undo); the art itself is untouched, and can be seen and brought back in the
  Symbol Editor. The document has no switch for it (the user's choice).
  All of the stroke is marked, the gaps in the art and up to 8 pixels around it too. (Until the end of 2026-12-30 only
  the art's own pixels were, so the mask of erased text was the text in pixels, and drawn at another
  size its outline showed around it, up to 102 of 255.) What follows the art's shape (the Magic Wand's
  Delete, the Erase mode, Content-Aware Fill) goes on 8 pixels into the empty room beside it. Something put in an
  erased gap later is hidden there. A stroke over nothing at all leaves no step.
* **Pixel selections** (Marquee, Oval Marquee, Lasso, Polygon Lasso, Magic Wand, Select All) choose a
  selected Bitmap symbol's instance, or the one under the pointer, as they would a bitmap, and stay in
  canvas pixels. Delete and Cut erase at the symbol's resolution. Copy, Cut, and Bitmap Via Copy/Cut
  give a bitmap of the pixels as the canvas shows them, at the canvas' resolution and without the
  instance's effects.
* **Paint Bucket and Gradient**: the similar pixels are looked for in the symbol's picture, a feather
  scales with the instance, and a gradient lies on the canvas as on a bitmap. Textures, patterns, and
  Web Dither keep the canvas' pixels, so they are coarser than the symbol at less than 100%.
* **Content-Aware Fill and Brush** copy from the symbol's own picture, at its resolution; with Use
  Entire Document from the canvas as it looks, at the canvas' resolution.
* **Filters** need a bitmap (the user's choice): they ask, and convert the instance first, also with
  pixels selected in it. Live Effects work as on any object.
* **Drawing**: a Bitmap symbol is flattened at its own resolution and scaled as one picture, its place
  rounded to whole pixels as a whole, so painting past its edge doesn't shift it. So paths and text
  in it get soft when the instance is larger than 100%, unlike in a Graphic symbol.
  But (2026-12-31, the user tried it first) scaled or turned, one with text or paths in it is drawn object by object
  as another type is, so they are sharp (`Element::shows_sharp_art`). The tools still work on the one picture; during a
  stroke the pixels it changes show that, the rest stays sharp. In perspective and sliced it is the one picture.
* **During a stroke** only the instance painted on shows it; the others follow at the release.
* **Undo**: strokes are the document's steps. The Symbol Editor's changes to the symbol's own objects
  stay through them, as for other symbols.
* **Symbol Editor**: a locked Painting layer on top holds "Painting" and the hidden "Erased Area" (red
  where the art is gone). The editor always shows the art whole, and must keep a way to (the user's
  rule): should it ever show what is erased as erased, it needs a switch for that. Unlock the layer to
  work on either (below).
* **Files**: Fireworks MX sees a Graphic symbol with the art behind bitmap masks and a Painting layer,
  which looks the same; FireCraft's marks (`FCRi`, [fireworks-png.md](../fireworks-png.md)) make it a
  Bitmap symbol again. A lone bitmap is put in a group behind its mask, because Fireworks MX applies
  a mask over a single bitmap twice
  ([masks.md](masks.md#a-fireworks-mx-bug-a-mask-over-one-bitmap-applied-twice)): checked with 17 gray
  steps, all the same. Saved by Fireworks MX, the marks are gone, and so is that group, so there it masks half-erased places twice again. Fireworks MX scales
  the objects one by one, so edges in a scaled instance differ slightly.
* **Back from Fireworks** (2026-12-30; `crates/doc/src/retouch_file.rs`): MX and CS6 drop FireCraft's marks when they save
  the file, but keep the layer, the bitmaps, the masks, and an effect's parameters. So the hidden Erased Area
  is always written, a transparent pixel if nothing is erased, with an effect that is off and carries a note.
  With it the symbol comes back as it was: tried with both programs, painted, erased, and untouched, as each
  type. Without the note (the Erased Area or its effect deleted in Fireworks) the symbol
  stays as Fireworks saved it: names are too weak a sign to change a symbol's type (the user's decision). What was changed in Fireworks goes first:
  * its type there (Button, Animation) stays;
  * masks that are no longer exactly those of the Erased Area, or new objects beside them, keep all the masks,
    now ordinary ones, and nothing counts as erased: it looks as it did there;
  * other objects put on the Painting layer go on a layer below it, "From Painting Layer";
  * with another layer above the Painting layer nothing is taken back: it would change what covers what.
  * MX also drops the 9-slice guides, as for every symbol.
* **Limits**: pixels copied by the Rubber Stamp (and a blend mode's colors) don't follow later changes of the
  art, and moved art leaves the touch-ups behind.
* **Inside another symbol's Symbol Editor** (2026-12-31): a Bitmap symbol's instance there is painted on as in the
  document, with every tool above. One level at a time (the user's choice): a stroke in the document never goes through
  a symbol to one inside it; open the outer symbol for that. The work is the inner symbol's, so all its instances
  show it, wherever they are, once the stroke is done. It is undone in the window it was drawn in; the
  undo steps of the document and of other Symbol Editors take it on, as they do a symbol's edited art
  (`Session::sync_symbols`, `DocState::take_symbols`). An undo in a Symbol Editor no longer shows other symbols as they were at that
  step: they are always the document's.
* **Speed** (`crates/engine/examples/bitmap_symbol_doc.rs`, debug build): an update of a stroke takes
  about 1 ms at 1200 x 800, 3 ms at 2400 x 1600, and 20 ms at 4000 x 3000, the press and the release
  up to 0.5 s at that size. A distorted 900 x 600 symbol on 1200 x 800: 2 to 7 ms with a 20 px tip,
  25 to 35 ms with a 200 px one, about as long as on one at 40%. Sliced: 1 ms at 900 x 600, 5 to 7 ms at
  2400 x 1600.
  Use Entire Document (`content_brush_timing.rs`) takes the picture from what the canvas has already
  drawn of each object, so a Live Effect that is slow to draw doesn't hold up the press:
  circles_hi_bs2_fc.png, distorted, with a big blur over the symbol, went from 1.8 s to 0.3 s.

### The Painting layer in the Symbol Editor

Decided with the user (2026-12-30): restricted like the Web Layer, but the bitmap tools work on it.

* Its icon in the Layers panel is a small picture, not a folder.
* The layer stays on top (under the Web Layer), shared across frames, with its name. It can't be
  duplicated or, in a Bitmap symbol, deleted, and has no sublayers; Flatten Layers and Merge Down leave it out. Where the
  Web Layer shows its notice this one shows its own, with its own **Don't show again**
  (`painting_layer_notice`). The eye and the lock work as on any layer.
* **In a symbol of another type it can be deleted** (2026-12-30), with Delete Layer or the trash button: what was
  painted goes, and all the art is back. Undo in the Symbol Editor brings it back. Made a Bitmap symbol
  again, the symbol gets a new, empty one; undo and redo never leave a Bitmap symbol without it.
* **Only the two bitmaps are on it.** New objects (shapes, paths, text, pasted, or duplicated ones)
  go on the nearest unlocked layer below it, a new one if there is none; nothing can be dragged onto
  it or off it. Copy or Cut, then Paste, takes a bitmap elsewhere.
* **Painting** has its opacity, but no blend mode or effects. **Erased Area** has none of them: only how
  opaque its pixels are counts. Neither can be grouped, masked, flattened, arranged, or converted to a
  symbol. (A blend mode or effects from an earlier file stay as they are.) They can be moved,
  transformed, hidden, locked, and deleted: that clears the paint, or brings all the art back.
* **Bitmap tools** work on the selected one of the two. With the layer current, unlocked, and nothing
  selected they work on Painting, whatever is under the pointer, and the first Brush or Pencil stroke
  or fill makes it. (Picking the layer deselects what is on others; a bitmap selected on another layer
  is still what they work on.)
* **Erased Area** is always listed, even with nothing erased (then it is a transparent pixel, not part
  of the symbol). Brushing on it hides the art, erasing on it brings the art back. Whatever is put
  there turns red, in any color or blend mode. Selecting it in the Layers panel shows it.

## Animation symbols

Fireworks MX's "animation symbols" (Modify > Animation > Animate Selection) are instances with
animation settings. The instance sits in one frame's cell (`ALSv`) and plays across the frames
after it. Measured on 2026-11-15 by creating instances with the JavaScript setters
(`setAnimInstanceNumFrames`, `…OffsetDist`, `…ScaleAmount`, `…StartEndOpacity`,
`…RotationAmount`), saving, and exporting every frame (`dom.currentFrameNum`,
`fw.exportDocumentAs` with PNG 32):

| Tag | Setting | Notes |
|---|---|---|
| `ANNi` | frames | Shown in its own frame and the next `ANNi - 1`; not drawn after that (8-frame document, 5-frame animation: frames 6-8 empty). `ANNi` 1 = not animated. |
| `ANXf`, `ANYf` | movement | Total at the last frame, linear: (40, 20) over 5 frames is +10, +5 per frame. **Rounded to whole pixels** each frame (mechscene2: 23.125 px over 9 steps). |
| `ASCf` | scale, percent | 100 → `ASCf` linearly, about the centre of the instance's bounds (20 px → 25, 30, 35, 40 at 200%). |
| `ANRi` | rotation, degrees | Linear, about the centre; **positive = clockwise**, counter-clockwise is negative (`ffffffa6` = -90). The setters' "cw"/"ccw" argument is ignored. |
| `ASOi`, `AEOi` | start and end opacity | Per mille of an 8-bit alpha (50% = alpha 128, written 501; 20% = 51, written 200). The start alpha is rounded, then each step's alpha (100 → 20%: 255, 204, 153, 102, 51; 50 → 100%: 128, 160, 192, 223, 255). |

Tags at their defaults (`ANRi` 0, `ASOi`/`AEOi` 1000) are left out; `ANNi ANXf ANYf ASCf` are always
written, in the order `ANNi ANXf ANYf ANRi ASCf ASOi AEOi` after `XFMi`. Start frame and loop count
setters stored nothing and changed nothing (the instance's own cell is its start).

* **Symbol frames:** step `k` shows frame `k` of the symbol (Animations.png: Planet has 8 frames and
  `ANNi` 8, Clock 2 and 2…).
* **Stacking in later frames: upside down.** In the frames after its own, Fireworks MX draws the
  playing instances in the reverse of their stacking order: in Animations.png the bottom instance
  (a cup) is in front from frame 2 on and the top ones (countdowns) end up under the planet.
  FireCraft draws them under the frame's own objects (that order is not measured: the later cells
  of both files are empty).
* In a shared layer an animation starts in the first frame; instances that don't animate show in
  every frame, as before.

### Creating and editing (measured in Fireworks MX, 2026-11-15)

* **Modify > Animation**: Animate Selection... (Alt+Shift+F8), Settings..., a separator, Remove
  Animation. With ordinary objects selected only Animate Selection is enabled; with an animation
  symbol selected only Settings and Remove Animation.
* **The Animate dialog**: Frames (5), Move (72), Direction (0), Scale to (100), Opacity (100) to
  (100), Rotate (0) with CW / CCW; Cancel, OK; for an existing animation (Settings) also Edit...,
  which opens the symbol. Move 50 at Direction 30 is stored as `ANXf` 43.30127, `ANYf` -25:
  Direction counts **counter-clockwise from the right**. Settings shows the stored movement
  rounded: 40, 20 appears as Move 45, Direction 333.
* **Animate Selection** = Convert to Symbol with the type Animation (`MSYi` 2) plus the settings,
  one undo step "Convert to Symbol". On an instance of a graphic symbol it makes a new animation
  symbol holding that instance.
* **Frames**: when the animation needs more frames than the document has, Fireworks MX asks "The
  animation of this symbol extends beyond the last frame of the document. Automatically add new
  frames?" (Don't show again, OK, Cancel); OK adds empty frames ("Add Frames").
* **Property inspector** for an animation symbol: "Animation" and a name; Frames, Opacity from/to,
  Scaling, Rotation with clockwise/counter-clockwise buttons (movement only in the dialog). Its
  W/H/X/Y cover the whole motion (a 20 x 20 square moved 40, 20: W 60). Changes are recorded as
  "Instance Properties". With Rotation 0 the direction can't be stored (it's `ANRi`'s sign), so
  clockwise stays selected.
* **Motion path**: a selected animation shows a dotted blue line through the centres of its
  placements, with a 6-pixel diamond outlined in white at each: green (0, 255, 0) at the start,
  blue (0, 168, 255) for the frames between, red (255, 0, 0) at the end. The cursor stays the
  arrow over them. Dragging them with the Pointer, each drag one "Instance Properties" step:
  * **the end** goes to the pixel under the pointer; the instance stays (a square centred at
    30, 30, released over pixel 90, 39: `ANXf` 60, `ANYf` 9);
  * **the start** moves the instance so its centre is under the pointer; the end stays;
  * **a frame between** moves the whole animation by the drag;
  * **Shift** keeps the dragged point at a multiple of 45 degrees from the other end: level or
    upright keeps the pointer's distance on that axis (83, 22 -> 83, 0), a diagonal takes the
    larger of the two (55, 66 -> 66, 66).

  While dragging, Fireworks MX moves only the path and the instance follows on release;
  FireCraft moves the instance along live.
* **Remove Animation** makes the symbol a graphic symbol ("Symbol Properties"); the instance keeps
  `ANNi` and the rest but no longer plays. **Only instances of animation symbols play.**

FireCraft implements all of the above (`engine::animation`, `AnimateSettings`, `PathPoint`; the
dialog, the prompt with "Don't show again" kept in the preferences, the inspector fields, the
motion path and its dragging in `ui-egui/src/motion_path.rs`). Not yet: the Layers panel's
"Animation Symbol" label, Edit > Insert > New Symbol.

FireCraft: `element::Animation` (read and written with the instance), `Layer::shown` (what a frame
draws, both renderers). mechscene2 and Animations.png now match Fireworks MX's exported frames to
the level of their first frame (Animations: 28-200 pixels differing per frame, first frame 114).
Not yet: setting animations up (Animate Selection, the Property inspector's animation fields),
selecting an animation instance in the frames after its own, and nested animations inside symbols.
