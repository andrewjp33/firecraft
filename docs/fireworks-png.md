# Fireworks PNG format notes

Derived black-box from files written by Fireworks MX (its shipped libraries/styles and documents it
saved under the oracle harness), then confirmed by having Fireworks MX open files FireCraft wrote.
Implementation: `crates/fwpng` (container) and `crates/io` (document mapping).

## Container

A normal PNG whose `IDAT` is the flattened canvas (32-bit RGBA), so every viewer shows it, plus:

| chunk | content |
|---|---|
| `mkBF` | 72 bytes: `FADECAFE 00000004` then zeros |
| `mkTS` | zlib: the document tree (below) |
| `mkBS` | zlib: a stub document, one 256x172 image reading "This file was created in Fireworks" (8 languages, "Fireworks 4"), presumably for Fireworks versions that can't read `mkTS`; optional |
| `mkBT` | one pixel tile each |
| `prVW` | zlib: thumbnail, `CAFEBEEF`, u16 width and height (longest side 112), 256-colour RGB palette, 128x128 palette indices; optional, FireCraft doesn't write it yet |

Fireworks MX also writes `sBIT` and `tEXt Software=Macromedia Fireworks MX`; neither is required.

What FireCraft doesn't read or write yet, chunk by chunk and tag by tag, with what a FireCraft
save changes: [fireworks-png-survey.md](fireworks-png-survey.md) (2026-11-15).

## Tree grammar

`TAG KIND { body }` with a 3-byte ASCII tag and kind `v` (vector of nodes), `i` (hex integer,
32-bit two's complement), `f` (decimal), `b` (`0`/`1`), `s` (u16 big-endian length in UTF-16 units,
then UTF-16BE; may contain `}`). Every observed file round-trips byte for byte through FireCraft's
parser/serializer (8 trees, 258 distinct tags).

## Tiles (`mkBT`)

`FACECAFE`, u32 id (referenced by `TIDi`), u32 flags (0/1, preserved), 64 zero bytes, zlib payload.
Image tiles (`TSZi{80}`, 128 px) inflate to 128×128 **A,R,G,B** straight alpha; mask tiles
(`TSZi{100}`) to 256×256 bytes. Tiles cover an element row-major in `TILv` order.

**Single-colour tiles: `TMCi`.** A `TILv` entry is either `TIDi` (a stored tile) or `TMCi`, a tile
of one colour given as ARGB hex (`ffff0000` opaque red, `ffffff` = `00ffffff` empty), stored
without pixels. Entries are one per tile, row-major, and mix in one image (measured 2026-11-15
with flattened script rectangles: a 300x200 green image is `TMCi, TMCi` for its two whole tiles
and `TIDi` for the four that run past its edge; a 256x128 red|blue image is two `TMCi`; a
256x128 cyan image with a yellow dot in its left tile is `TIDi, TMCi`). Fireworks MX keeps them
on re-save. FireCraft reads them (a `TMCi` fills its tile, clipped to the image) and writes them
for every image tile whose pixels inside the image are all exactly one colour (transparent ones
included, their colour kept), partial tiles at the image edge too. Checked 2026-11-15: Fireworks
MX opened FireCraft re-saves of solid_color_tiles, solid_color_bitmaps, tubes2, 769_edit2 and
study5 (up to 334 `TMCi`) and drew them pixel for pixel as it draws the originals; study5's file
shrank by 58 KB, solid_color_tiles' by 11%. 20 of the reference files use them, mostly empty tiles; the reference
images `solid_color_bitmaps.png` and `solid_color_tiles.png` cover the opaque cases.

**Fireworks CS6 mixes up bitmaps without any `TIDi`**: opening a file with several, it shows the last one
(its size and color) in place of each, also in files it saved itself, and saving then keeps that
(measured 2026-12-20; Fireworks MX opens them correctly). So FireCraft stores the first tile of a bitmap
whose tiles are all of one color, as `TIDi`; CS6 then opens them correctly, also beside bitmaps that only
start with a `TMCi`.

## Document

```text
MKBv  FRCi frames, RQNi ?, XLCf/YLCf canvas origin, WIDf/HITf size, RESf, RSUi (1 = per cm),
      BGCi canvas ARGB (alpha 0 = transparent),
      [PLLv brushes, FLDv fills, GLDv gradients, EFDv effects, MSLv masks/textures, PATv, EXPv export,
       MNFv]  preset lists: optional
      LYLv  LAYv*  (bottom layer first)
      GRDv grid, GDSv guides, OSBi, OSAi
LAYv  BKGb, URLb (web layer), LNMs name, MSLb (unknown; 1 on the Web Layer), MCLb (1 = own content per
      frame, 0 = shared across frames: Fireworks then shows cell 0 in every frame), DISb (expanded),
      CLLv  CELv* (one per frame)  { LCKb, ELMv elements }, VIFv { VISb }
IMGv  XOFf YOFf XLCf YLCf (document space), WPXi HPXi, TSZi, TILv { TIDi* }
      pixel buffer/tile grid at (XLC, YLC) sized WPX x HPX; visible image rect is
      (XLC+XOF, YLC+YOF)..(XLC+WPX, YLC+HPX): XOF/YOF hide the buffer's top-left strip
      (Fireworks MX's bitmap constructor 0x62acd0; reader 0x7b4ff9)
PTHv  PATv { BCLi stroke ARGB, FCLi fill ARGB, BPLv brush preset, FPLv fill preset, TXBv/TXFv textures },
      BRPi, PTTi, FOTb, RNDi, TOXf.., PSXf..PFYf (gradient handles), EFLv effects,
      PBLv { PBPv* { ISCb closed, BSLf, PPCi, PBTv* { XLCf YLCf [XPCf YPCf] [XSCf YSCf] ... } } },
      PCLv (cached flattened stroke polyline with pressure)
TXBv  (stroke texture; TXFv fill texture) INMs name, MSKv { WPXi HPXi TSZi{100} TILv { TIDi* } }:
      8-bit mask = 255 - grey of the texture image, 256 x 256-byte tiles with tile flags 1
      (MX refuses mask tiles with flags 0); Fireworks draws from this mask, not its folder.
      TOXf/TOYf on the path: texture origin (document space)
TXTv  text attributes (FONs, PTSf, BOLb...), TFSv runs, cached IMGv
GRPv  GRTi, ELMv
(any) OBNs object name (Layers panel), after the object's own data, before BLDi/EFLv/OPAi;
      VISb (first child) hidden; BLDi blend mode; OPAi opacity in tenths of a percent
      LCKb locked (Fireworks CS's per-object lock, after VISb; CS writes it on every object,
      some MX objects carry LCKb 0; MX ignores it). FireCraft writes it when set or as read.
MSLv  (root) MSTv* symbol definitions: UNMs name, MSNi id, MSYi type (absent Graphic, 1 Button
      with FRCi 4 states, 2 Animation), MOXf/MOYf, LUTs, own LYLv (Layer 1 + Web Layer), GRDv,
      GDSv, FRCi frames, OSBi, OSAi, BGCi, ATSb 1, IDSb, DVLb, IODb; LFNs/LMNi when linked to a
      library file. Convert to Symbol centres the content on the symbol origin (a 50x40
      rectangle at (10,10) becomes -25..25 x -20..20; the instance matrix translates by (35,30))
ALSv  symbol instance: MSNi (symbol id), ALNi (buttons), MTXv (M00 M01 M10 M11 M20 M21: symbol
      space -> document space, row-vector convention), XFMi 0, ANNi (= the symbol's frame
      count for new instances), ANXf 0, ANYf 0, ASCf 100 (not yet decoded further); ATMv (Fireworks
      CS): where the instance was placed, at scale 1. Moving the instance moves it by the same;
      scaling, turning and flipping leave it (measured in CS6, 2026-12-20). CS6 stretches a 9-slice
      symbol's bitmaps differently when it doesn't match. FireCraft writes it for new instances of
      9-slice symbols (since 2026-12-30)
```

Bezier control points (`XPC/YPC` predecessor, `XSC/YSC` successor) are **absolute** coordinates and
are omitted when they coincide with the anchor.

## What Fireworks MX requires (bisected with `tools/fwmx-oracle/fw_inspect.sh`)

* Every tile id referenced anywhere in the trees must exist, or Fireworks silently drops content
  (a whole layer, in one test). FireCraft therefore carries over every original tile still
  referenced by preserved nodes.
* A path needs **`RNDi`** (per-object id) and **both `BCLi` and `FCLi`** in `PATv`, even with no
  stroke or no fill. Without them the file fails to open (error `0x8004142B`).
* **Child order matters for paths.** MX reads a path's effects, blend mode and opacity only in
  its header: `VISb LCKb PATv BRPi PTTi FOTb EFLv RNDi TOXf TOYf BLDi OPAi PCFb PSX..PFY PBLv
  PCLv PRIv ... OBNs`; after the points they are ignored (FireCraft wrote opacity there, so MX
  showed FireCraft paths fully opaque until 2026-11-05). Bitmaps: `... TILv BLDi OPAi EFLv
  OBNs`. Verified by letting MX set opacity, blend mode and name (`setOpacity`, `setBlendMode`,
  `setElementName`) and reading its save.
* `OPAi` = floor(byte * 1000 / 255) of Fireworks' opacity byte; reading, byte =
  round(OPAi * 255 / 1000) (500 and 501 -> 128, 498 -> 127).
* Not required: preset lists, `prVW`, `mkBS`, `sBIT`, `tEXt`, `PCLv`, textures, gradient handles,
  `BZLv`/`NSDf` on points, `RQNi`.

## Shape primitives (PRIv)

A rectangle drawn with Fireworks' Rectangle tool is a *RectanglePrimitive*: its `PTHv` has
`PTTi 1`, `TOXf`/`TOYf`, `PCFb`, `PSXf..PFYf` after `RNDi`, and after the points a
`PRIv { PCFb, PSXf..PFYf, MTXv (row vectors: M20/M21 translation), RCTv { RDSf roundness,
LFTf, TOPf, RITf, BOTf base box } }` (CS adds `RDMb`). Fireworks MX and CS rebuild the shape
from `RCTv` and `MTXv`, not from the path points (verified with tools/fwmx-oracle: moved
points with the old record reopen at the old place).

Roundness `RDSf` (0..1) is the corner radius as a fraction of half the shorter side (hd.png:
0.3 on a 209x123 box gives radius 18.45). The outline: 4 corners clockwise from top left, or
with rounding 8 points from the left end of the top edge, each corner a quarter circle with
handles 0.5523 of the radius.

FireCraft keeps the record as `Path::rect` (`RectShape`: base box, roundness, matrix). Moves
and affine transforms update its matrix; editing points makes the path plain (no `PRIv`). On
read and write, a record that doesn't match the points (files saved by FireCraft before it
kept primitives) is fitted to them by an affine transform, or dropped. FireCraft's Rectangle
tool draws primitives, which Fireworks MX opens as RectanglePrimitive objects (verified:
sharp, rounded, and rotated rounded, rendering the same as FireCraft).

## Fireworks CS files

A Fireworks CS5 tree holds two documents: `MKBv` (the classic one, which Fireworks MX reads;
in CS files its root also has `VRSi`/`VRMi` version fields and `PIDs`, `PILb`, `ILLb`, `IMPb`,
`LSMv`, `ZSLv`), followed by a second top-level node, `PDCv` (`VRSi`, `VRMi`, then the whole
document again, CS's own copy). For a file with one page and no sublayers FireCraft reads `MKBv`
and writes only it; it removes the CS-only root fields, since with them CS expects the `PDCv` and opens an empty
canvas (seen on a re-saved CS5 file). Without them CS reads the file like one from MX.

### Pages

Measured with Fireworks CS6 (`tools/fwcs6-oracle`) on 2026-12-19. A file with several pages has one
`PDCv` per page after `MKBv`, in page order, each a whole page: `PGNs` name, `PIDs` id, its own
size, resolution, canvas, frames (`FRCi`, written twice with the same value), `EXPv` and `LYLv`.

* `MKBv` repeats the **first page that isn't the master page**, whichever page was open when
  saving; the two have the same `RQNi`. Its Web Layer is first, a `PDCv`'s last.
* Sublayers: see below. In `MKBv` their objects are the parent layer's own.
* A page linked to the master page (its size, resolution and canvas) has `PILb{1}`.
* The master page has `IMPb{1}`. On the other pages it is a link in `LYLv`,
  `MPLv{PIDs (the master's), DISb, LNMs, VIFv}`; `MKBv` has a copy of the objects instead, in a
  layer named "Master Page Layer".
* A layer shared between pages is stored once, in `MKBv > LSMv > LSEv{UIDs, ISPb, LAYv}`; pages
  (and `MKBv`) have `LSAv{UIDs, ISPb}` in its place in `LYLv`.
* Symbols (`MSLv`) are stored once, in `MKBv`; pixel tiles are shared by all pages.

FireCraft opens the page in `MKBv`, and reads the others from their `PDCv` when they are first shown
(`crates/io/src/pages.rs`; what pages do: [behavior/pages.md](behavior/pages.md)). Saving writes
pages not shown yet back as read. The others are written, but a layer whose objects haven't changed
keeps CS's node (so its master page link or sharing); a changed one is written anew, a changed master
page layer as the page's own. A change to a shared layer is made in `LSMv`, once. `MKBv` and the
file's picture are always those of the first page that isn't the master page. A file with one page
is saved with a `PDCv` only if it needs one: for sublayers or a name other than "Page 1".

CS6 renders every page of a file re-saved this way the same as the original's. Fireworks MX opens
these files, showing the page in `MKBv`, and drops the others when it saves.

### Sublayers

Measured with Fireworks CS6 on 2026-12-19. A sublayer is an `LSLv`, built like a `LAYv`, among the
objects in a layer's `ELMv` (so it has a place in the stacking), or in another sublayer's; `LLLi` is
its depth, 0 for a layer.

* It is in **one frame** of its layer. Made in a document with several frames it has a cell and a
  `VISb` for each, but its objects and its lock are always in its **first** cell, whichever frame
  it is in, and hiding it clears every `VISb`. Frames added later don't add cells. One shared
  across frames (`MCLb{0}`) has one cell and a `VISb` per frame, and is still stored in one frame.
* It can be empty. `VIFv` hides it and its cell's `LCKb` locks it. Locking a layer also sets
  `LCKb` on its sublayers; hiding one leaves theirs alone.
* `MKBv` has the objects without the sublayers, and **doesn't tell which were hidden or locked**:
  a hidden sublayer's objects are visible there.
* Symbols exist only in `MKBv`, and keep their sublayers there.

FireCraft keeps a layer's objects in one list and the sublayers beside it
(`crates/doc/src/sublayers.rs`; what they do: [behavior/layers.md](behavior/layers.md#sublayers)).
`crates/io/src/sublayers.rs` reads them from `PDCv` (from `MKBv` in symbols) and nests the objects
again on saving. A document with sublayers is saved with a `PDCv` even if it has one page; one
made in FireCraft gets the page and `MKBv`'s CS root fields as Fireworks CS6 writes them. In
`MKBv` the objects of a hidden sublayer are hidden one by one, so Fireworks MX doesn't show them.

## Clipboard

Fireworks MX copies objects as a clipboard format named **"PNG"** holding a complete Fireworks
PNG cropped to the copied objects, with the root `XLCf`/`YLCf` set to their original top-left
(also "Fireworks Internal Clipboard Format 3.0", CF_DIB/CF_DIBV5 and OLE wrappers). It pastes
"PNG" back as editable objects, including FireCraft-written ones. Under Wine the format is the
X11 target `image/png` (with Wine's `explorer` running, as in a desktop session); see
`docs/behavior/clipboard.md`.

Fireworks MX renders FireCraft-written documents the same as FireCraft (strokes: see
`docs/behavior/strokes.md`).

## Compatibility levels (design)

Fireworks MX reads the MX structure in a file (`MKBv`), also when Fireworks CS's pages (`PDCv`)
follow it, and MX files open fine in CS versions. Measured with the oracle (`fw_inspect.sh`):

* MX **ignores unknown nodes** anywhere in the tree (root vectors and scalars, inside elements,
  brand-new tags) and opens the file normally.
* MX **drops unknown nodes when it re-saves** a file.

So FireCraft saves in tiers:

1. **Fireworks MX (default).** MX structure. Features MX lacks are either *baked* into ordinary
   objects (e.g. the 9-slice Scaling tool reshapes paths/bitmaps directly) or stored as extra nodes
   MX ignores, using the CS tag names where CS defines them (e.g. 9-slice guides on a symbol as
   `NGSv{NGLb,NGKi,NGCf x4 (top, bottom, left, right),NGMv,NGVv}`). The file opens in MX and CS;
   editing and re-saving in MX loses only the extras.
2. **Fireworks CS6 (planned, opt-in on Save As/Export).** For documents whose features need CS6 to
   understand them (CS states). Files with several pages already keep CS's structure ("Pages"). FirePixel's reader/writer (Apache-2.0) is the reference for
   that structure.

Fireworks CS5 opens FireCraft's MX-format files, including CS features stored the CS way
(9-slice symbol guides, per-object locks), and FireCraft opens CS5's files (it reads `MKBv`; see
"Fireworks CS files" above). Checked by hand in CS5.

## FireCraft extensions

FireCraft's own data, written as extra nodes or keys. Fireworks MX opens such files normally and
ignores what it doesn't know; whether the data survives Fireworks MX re-saving the file depends on
where it is (next section).

| Where | Node / key | Meaning | After a Fireworks MX re-save |
|---|---|---|---|
| root `MKBv` | `FCMi` | Colour math: `1` = high precision (double-precision blend modes and Hue/Saturation). Absent = Fireworks-exact. | lost (tested) |
| root `MKBv` | `FCPi` | `1` = perspective symbol instances use the pixel-correct warp. Absent = Fireworks MX's. | lost (tested) |
| root `MKBv` | `FCTi` | `1` = text saved as Fireworks CS writes it (CS's block, fonts named so CS draws their exact style); absent = exactly as Fireworks MX writes it, unless the file is Fireworks CS's (`VRSi`); `0` = the same, in a file with several pages (which keeps `VRSi`). The document's Text setting, Modern (`1`) or Legacy ([behavior/text.md](behavior/text.md#the-text-setting)). | lost (Fireworks MX rewrites the root) |
| `MKBv > LYLv > LAYv` | `UIDs` | The layer is shared between pages: the id of its `LSEv` (see "Pages"). Fireworks CS writes an `LSAv` there, which MX can't show; FireCraft writes the layer itself. | lost with the pages |
| object (`IMGv`, `PTHv`, `GRPv`...), after `BLDi` | `FCBi` | Which version of a blend mode that Fireworks MX and CS draw differently (`BLDi` 11-14 and 29: Hue, Saturation, Color, Luminosity, Tint): `1` = CS's, `0` = MX's ("classic"). Written only where the file's own Fireworks would draw the other; absent = CS's if the root has `VRSi`, else MX's ([behavior/blend-modes.md](behavior/blend-modes.md#two-versions-of-four-modes)). MX and CS6 open such files normally (tested 2026-12-24: bitmap, path, group). | lost (tested, MX and CS6) |
| Color Fill `EPSv` | `firecraft_blend` key | The same for the effect's `Blendmode` (and its Erase, which only this effect has twice): `cs` or `classic` | lost (tested, MX and CS6) |
| `EXPv` | `FCFi` `FCQi` `FCAi` `FCLb` `FCJb` `FCMi` `FCOi` `FCXb` `FCZi` | Export: WebP/JPEG XL/AVIF/ICO format, ICO sizes, quality, alpha quality, lossless, full-resolution JPEG color, matte, PNG optimizer level, Smoother alpha ([behavior/export.md](behavior/export.md)) | lost (tested) |
| `TXTv` | `FAWi` | `1` = the text block grows with its text (made with a click, not a drag). Fireworks' own `ATEb` says the same and is written too; kept for FireCraft up to 0.5.2 | untested; probably lost (Fireworks MX rewrites text records) |
| `TXTv` | `FMLb` | `1` = the text is laid out by Fireworks MX's rules although it has Fireworks CS's block (`TFTi`, `LFAf`..`BOAf`, written so CS doesn't treat it as legacy text; [behavior/text.md](behavior/text.md#fireworks-css-legacy-text)). Fireworks CS ignores it. | lost (tested 2026-12-14, MX and CS6; MX drops the CS block too); after a CS6 re-save the text is CS's, as CS laid it out |
| `TXTv` | `FMYf` | How far `TOPf`/`BOTf` were moved so Fireworks CS's first baseline falls on FireCraft's (CS lays text out from `TOPf` with its own baseline rule; [behavior/text.md](behavior/text.md#fireworks-css-legacy-text)). FireCraft subtracts it on reading. | lost with `FMLb` |
| `ALSv` (instance) | `FCIi` | The Interpolation the instance is drawn with, numbered as Fireworks' `EditTransformMode`: 1 Bicubic, 2 Bilinear, 3 Soft, 4 Nearest Neighbor. FireCraft writes it on every instance (its own setting, else the document's from Preferences), so the file reopens looking as saved on any computer; absent (Fireworks' files) = Preferences > Interpolation, as Fireworks draws them. Fireworks MX and CS6 open such files normally (2026-12-07, bolBadge.png re-saved by FireCraft: MX's render identical to the original's). | lost (tested, MX and CS6) |
| `MSTv`, `LAYv`, `GRPv`, `IMGv` | `FCRi` | A Bitmap symbol ([behavior/symbols.md](behavior/symbols.md#bitmap-symbols-firecraft-2026-12-30)): `1` on the symbol (`2` on one of another type that was painted on as a Bitmap symbol), `1` on its Painting layer, and on each group FireCraft wrapped its art in; `2` on the hidden erased area. Without them it is a Graphic symbol with masks and one more layer. | lost (tested, MX and CS6), but `firecraft_symbol` tells |
| `DCEv` of a disabled Hue/Saturation on the hidden erased area | `firecraft_symbol` | `bitmap` in a Bitmap symbol, `other` in one of another type that was painted on: the same as `FCRi`, for files Fireworks saved. | kept (tested, MX and CS6) |
| `ALSv` (instance) | `FCXf` `FCYf` | How far the user moved the instance off whole pixels (-0.5 to 0.5, already in `MTXv`): its bitmaps show it ([behavior/symbols.md](behavior/symbols.md)). Written only when not 0. Fireworks MX and CS6 open and draw such a file exactly as without it (2026-12-24, `shrink_probe` with PLACING=moved): the bitmaps on whole pixels. | lost (tested, MX and CS6) |
| `ALSv` (instance) | `FCEb` | `1` = the user gave the instance a sub-pixel size: its bitmaps are drawn at exactly `MTXv`'s place and size ([behavior/symbols.md](behavior/symbols.md)). Fireworks MX and CS6 open and draw such a file exactly as without it (2026-12-24, `shrink_probe` with PLACING=exact). | lost (tested, MX and CS6) |
| `MSTv` | `FNGv` | 9-slice guides of a symbol that has a skewed or perspective instance, in place of `NGSv` (same `NGCf` values), because such an instance hangs Fireworks CS5. CS and MX ignore it; FireCraft reads either. | untested |
| `TXBv`, `TXFv` | `FTPv { FTMs MSKv }` | A texture scaled with its object ([behavior/strokes.md](behavior/strokes.md#scaled-textures)): its placement (`a b c d e f`: tile point to texture origin) and its own tile. The `MSKv` beside it is the result as a plain tile, which is what Fireworks draws. | lost (tested 2026-12-15, MX and CS6); the result stays, so it looks the same |
| effect `EPSv` | `firecraft_effect` key | A FireCraft effect stored as a Fireworks one (`grayscale`: Hue/Saturation at −100, [behavior/effects.md](behavior/effects.md)) | **kept** (tested), even when the effect is edited |
| effect `EPSv` | `firecraft_param__<setting>` keys | A setting shown in the Parameters panel: `<id> <rank> <name>` (16 hex digits, the panel's order, the user's name for it); `<setting>` is the effect's key, or `psfx/<sub-effect>/<field>` for PS Live Effects, with every character but letters, digits and `_` written `$XX` (hex per UTF-8 byte, `$` too) so the key is a JavaScript name ([behavior/effects.md](behavior/effects.md#parameters-firecraft)) | **kept** (tested 2026-12-10 on Gaussian Blur and Eye Candy's Bevel Boss: Fireworks MX's render identical with and without the key). Adding an effect in MX's Property inspector writes the object's effects out as a script with the keys unquoted: the `firecraft_param:<setting>` keys FireCraft wrote until 2026-12-11 stopped it with "error: missing } after property list" (no effect added). The new keys pass, `$` and names with quotes or backslashes included, and come through unchanged (tested 2026-12-11). FireCraft renames old keys when it reads a file. |

## Data that survives a Fireworks MX re-save (tested 2026-11-10)

**Why most extensions are lost.** On save, Fireworks MX writes the records it understands (the
document root, `EXPv`, text...) from its own internal structures, so fields it doesn't model are
dropped. An effect's parameters are the exception: an `EPSv` is an open dictionary of
`DCEv{DCKs key, DCVs value}` pairs (Fireworks effects are MOA plug-ins, and their parameters a
dictionary the host stores without understanding it). Fireworks MX loads the whole dictionary, lets
the effect's dialog change only the keys it knows, and writes the whole dictionary back.

**What was tested.** FireCraft wrote a carrier onto a bitmap (rainbow.png), each case its own file
opened in its own Fireworks MX session, listed through the scripting API, saved by Fireworks MX, and
read back with `dump_tree`. A dialog was caught by screenshot and dismissed by a click.

| Carrier | Opens | In Fireworks MX | Picture | Keys after re-save |
| --- | --- | --- | --- | --- |
| unknown `EffectMoaID`, without `mkbFile_WriteOnly_TemporaryEffectUiName`, on or off | yes, no dialog | dropped silently | unchanged | lost |
| unknown `EffectMoaID` **with** `mkbFile_WriteOnly_TemporaryEffectUiName` "FireCraft Data" (a plug-in-host ID `{d810e821-f86b-11d0-4669726543726166}` or any other, `{f12ec7af-...}`) | yes, with the missing-effects dialog | kept, listed as "FireCraft Data" | unchanged | kept, a 4096-character value byte for byte |
| a real plug-in effect (Splat LE Edges) whose plug-in isn't installed, plus extra keys | yes, with the missing-effects dialog | kept | unchanged | kept, extra keys too |
| Hue/Saturation (all 0), `EffectIsVisible false`, extra keys incl. a 4096-character value | yes, no dialog | kept, a disabled Hue/Saturation; scripts read the keys (`effect.fc_payload`) | unchanged | kept, byte for byte |
| the same on a hidden 1×1 transparent bitmap named "FireCraft data" | yes, no dialog | the object kept, hidden, named | unchanged | kept |

**Missing effects.** Fireworks MX keeps an effect it can't load (a plug-in that isn't installed:
removing EyeCandy4000.8bf and Splat LE-eng.8bf from a copy of the install kept all 45 effects of
plugin_test_windows.png and their 462 plug-in keys through a re-save) and says so on opening:
*"This document uses live effects or filters that are not currently installed. Objects using
missing effects are editable, but will not display the effects."*, listing them by their
`mkbFile_WriteOnly_TemporaryEffectUiName`. Without that key an effect it can't load is dropped
silently. Not a plug-in cache: deleting Fireworks.mch changed nothing. (FireCraft writes the key on
every effect it creates; effects it reads keep the record as it was.)

Earlier, with the Grayscale effect: Fireworks MX keeps the extra key when the user *edits* that
effect in Fireworks MX; it renames the effect ("Hue/Saturation...") and stores its new values
(minions_banana2_gray.png).

**Two recipes** (Grayscale uses the idea; Bitmap symbols use the second one since 2026-12-30):

1. *Named missing effect*: any `EffectMoaID` no Fireworks has (e.g. `{d810e821-f86b-11d0-4669726543726166}`,
   "FireCraf" in the plug-in host's format), `EffectIsVisible true`, `name` and
   `mkbFile_WriteOnly_TemporaryEffectUiName` "FireCraft Data", then FireCraft's keys. Clear to a
   user (it says what it is) but Fireworks MX shows the missing-effects dialog every time the file
   opens.
2. *Disabled neutral effect*: `EffectMoaID {3439b08d-1922-11d3-9bde00e02910d580}` (Hue/Saturation),
   `EffectIsVisible false`, `name Hue/Saturation...`, `category Adjust Color`,
   `MB_filter_preview_tile_size -1 -1`, `hue_amount 0`, `saturation_amount 0`, `lightness_amount 0`,
   `hls_colorize false`, then FireCraft's keys. No dialog, draws nothing even if enabled, but looks
   like an ordinary (disabled) Hue/Saturation.

Either one on an object carries object data (it travels with the object: duplicated, moved,
deleted with it); on a hidden 1×1 transparent bitmap, named so a user can tell what it is, it
carries document data.

**Design rules for using it** (from the tests and the Grayscale case):

* Users see it in Fireworks MX: the effect in the object's effect list (and, for recipe 1, the
  dialog on every open), the carrier object (hidden) in the Layers panel. They can delete it, move
  it or enable it. Write it only when there's FireCraft-only data to keep, never on every file.
* Fireworks MX keeps the keys even when the user changes what they describe. Store, next to the
  data, what it was written for (for document settings: the Fireworks MX values saved alongside,
  e.g. the `EXPv` format), and use the data only while that still holds; otherwise Fireworks MX's
  change wins.
* Prefix keys (`firecraft_...`), include a version key, keep values text (they're `DCVs` strings;
  4 KB tested).
* Reading back: FireCraft finds the carrier, applies its data, and doesn't show the carrier object
  or effect as ordinary content (it would rewrite them on save).

**Not tested yet:** copy and paste in Fireworks MX, symbols and groups, Fireworks CS5/CS6 (not
runnable here; CS may differ), values much larger than 4 KB, whether the missing-effects dialog can
be avoided for recipe 1.

**Re-running the test:** to simulate a missing plug-in, copy the Fireworks MX folder and move its
`.8bf` files out of the copy's `Plug-Ins`, then run that copy; the dialog needs a click on OK
(`tools/fwmx-oracle/xin.py click`) before a script continues. Build a file with the carrier (a short `firecraft-engine` example that opens
an image, pushes an `EffectEntry::from_pairs(...)` onto its objects and saves), open it in Fireworks
MX with a script per file (`tools/fwmx-oracle/fw_inspect.sh` pattern: `fw.openDocument`, read
`element.effectList.effects[k].<key>`, `fw.saveDocument`, then `fw.quitApplication`), and check the
re-saved file with `cargo run -p firecraft-fwpng --example dump_tree -- file.png | grep DCKs`.
