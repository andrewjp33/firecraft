# Roadmap

Priorities follow Fireworks MX's everyday workflow. Each item is "done" when it matches Fireworks MX
(measured with the oracle where possible) and is covered by tests.

## Done

- Fireworks PNG container, lossless tree, tiles; open/save verified in Fireworks MX; plain
  MX-format saves that Fireworks CS5 also opens (checked by hand)
- Workspace: menus, Tools panel with flyouts (a slot keeps showing its last tool, and its letter key goes back to it, as in Fireworks CS6), Property inspector, Layers, Frames/History, Library;
  document windows (move, resize, minimise/maximise, Cascade/Tile) or tabs
- Rendering: blend modes (Fireworks CS6's, with MX's version of the five CS changed,
  [behavior/blend-modes.md](behavior/blend-modes.md)), gradients (all 11 MX types), masks, symbol instances (perspective),
  animation frames and playback, Live Effects and the bundled Eye Candy / Splat LE filters
  ([parity.md](parity.md))
- Tools: Pointer, Select Behind, Subselection (path points; members inside groups), Scale /
  Skew / Distort / rotate with live preview, 9-slice Scaling tool, Marquee / Oval Marquee (Normal,
  Fixed Ratio and Fixed Size styles), Lasso and Polygon Lasso (Fireworks MX's pixels exactly for
  Hard and Anti-alias), Magic Wand (Classic + Smooth anti-alias), Live marquee for all of them
  (Fireworks CS: changing Edge or Tolerance redoes the selection just made), Line, Pen, Rectangle (primitives with roundness), Ellipse,
  Eyedropper, Hand, Zoom, Brush, Pencil, Eraser, Rubber Stamp, Paint Bucket ([behavior/painting.md](behavior/painting.md))
- `[` and `]` change the painting tools' tip size, with Shift its Edge, and Alt+right-drag the size, as in Photoshop
  ([behavior/painting.md](behavior/painting.md#size-and-edge-keys)); P pauses a stroke, which the next
  press goes on with ([behavior/painting.md](behavior/painting.md#pausing-a-stroke))
- Select > Expand Marquee, Contract Marquee, Border Marquee, and Smooth Marquee, previewed while the
  amount is chosen ([behavior/selection.md](behavior/selection.md#expand-and-contract-marquee))
- Select > Convert Marquee to Path (FireCraft's own tracer: smooth curves, exact corners, a
  dialog with a live preview) and
  Modify > Convert Path to Marquee (Fireworks CS6's pixels for Hard and Anti-alias, on a new
  empty bitmap), two Fireworks CS commands ([behavior/marquee-path.md](behavior/marquee-path.md))
- Commands > Creative > Fade Image (Fireworks CS's Auto Vector Mask), with a live preview
  ([behavior/masks.md](behavior/masks.md#fade-image-auto-vector-mask))
- Crop tool, Edit > Crop Document and Crop Selected Bitmap, saved as Fireworks MX saves a crop
  (moved canvas origin) ([behavior/crop.md](behavior/crop.md))
- Masks, editing (v0.3.0, [behavior/masks.md](behavior/masks.md)): the Layers panel's mask rows
  with rendered thumbnails, the link chain and an arrow that lists a mask and the objects inside
  (select, rename, drag in, within and out); selecting the mask; Modify > Mask (Reveal/Hide All,
  Reveal/Hide Selection, Group as Mask, Disable, Link, Invert, Delete Mask with Apply, Discard
  or Break Apart), Edit > Paste as Mask and Paste Inside, the Add Mask button; the Property
  inspector's mask settings; painting on bitmap masks; Group/Ungroup/Convert to Symbol/Break
  Apart inside masks; mask flags (`LNKb`, `MENb`, `MNAb`) and caches saved as Fireworks MX
  saves them
- Modify > Canvas > Canvas Size (units, anchor) and Image Size (pixel/print size, resolution,
  constrain, resample methods) ([behavior/canvas-size.md](behavior/canvas-size.md))
- Pixel selections belong to the canvas: picking another bitmap in the Layers panel keeps the
  marquee and applies it to that bitmap ("Edit Bitmap"); selection changes are undo steps and undo
  brings the marquee back ([behavior/selection.md](behavior/selection.md))
- Empty bitmaps: the Layers panel's New Bitmap Image and Edit > Insert > Empty Bitmap, removed again
  when deselected unused ([behavior/painting.md](behavior/painting.md#empty-bitmaps))
- Text tool: click or drag to make text, in-place editing, per-character formatting, Property inspector,
  Missing Fonts, Fonts folder, saving text Fireworks MX opens ([behavior/text.md](behavior/text.md))
- Fills: Fill Options, Edit Gradient (stops, opacity, presets), Web Dither, Pattern, handles on the
  canvas, Gradient tool, Hard/Anti-Alias/Feather edges ([behavior/gradients.md](behavior/gradients.md))
- Content-Aware Fill tool (FireCraft's own, in the Paint Bucket's slot): replaces a pixel selection or
  the similar pixels with what continues their surroundings
  ([behavior/content-aware-fill.md](behavior/content-aware-fill.md))
- Content-Aware Brush tool (FireCraft's own, in the Rubber Stamp's slot): what is brushed over is replaced
  while dragging, inside marching ants ([behavior/content-aware-fill.md](behavior/content-aware-fill.md#the-brush))
- Magic Wand: Close gaps and Use Entire Document (FireCraft's own), so outlines that don't quite meet can be
  selected inside, paths too
  ([behavior/magic-wand.md](behavior/magic-wand.md#close-gaps))
- Selection Brush tool (FireCraft's own, in the Lasso's slot): painting adds to the pixel selection, with Alt
  it takes away ([behavior/selection.md](behavior/selection.md#selection-brush))
- Objects: clipboard (shared with Fireworks), Duplicate/Clone, Group/Ungroup, Arrange, Align,
  Rotate/Flip, Numeric Transform, names, per-object show/hide and lock, Layers panel reordering,
  Superselect/Subselect, live dragging, Modify > Flatten Selection, Merge Down and Flatten Layers
  ([behavior/objects.md](behavior/objects.md#flatten-selection))
- Live Effects editor in the Property inspector
- Fireworks CS6's layer styles as "PS Live Effects": all ten sub-effects drawn and edited in a
  dialog, measured against CS6 (shadows, glows, strokes, overlays, gradients and smooth bevels within a
  few levels; satin contours, patterns and noise approximate) ([behavior/ps-live-effects.md](behavior/ps-live-effects.md))
- Window > Align: Fireworks MX's Align panel (Align, Distribute, Match Size, Space, To Canvas,
  and Anchors mode for path points), plus Fireworks CS6's Space by a gap in pixels
  ([behavior/align.md](behavior/align.md))
- All of Fireworks MX's filters as Live Effects and in the Filters menu: Auto Levels, Levels and Curves
  (editors with histograms and Auto), Blur, Blur More, Sharpen, Sharpen More, Unsharp Mask, Find Edges,
  Invert; bit-exact except Unsharp Mask and Invert's soft edges ([behavior/effects.md](behavior/effects.md))
- Symbols: Convert to Symbol, Library, Symbol Editor, Break Apart, 9-slice symbols (`NGSv`)
- Clean-room oracle tooling and UI test helpers (`tools/fwmx-oracle`)
- Optimize panel, Preview and File > Export: GIF, animated GIF, JPEG, PNG 8/24/32 with Fireworks MX's
  palettes and settings (stored in `EXPv` as Fireworks MX does), its TIFF 8/24/32 and BMP 8/24, plus ICO
  with a choice of sizes (icons open too, a page for each size) and WebP, JPEG XL and AVIF with Quality and Alpha Quality; Auto Crop/Auto Difference; exact alpha with the Exact palette; lossless PNG optimizer (OptiPNG-style
  levels); the color table with edited, locked and transparent colors, custom palettes, Load/Save Palette
  ([behavior/export.md](behavior/export.md))
- File > Open Recent: Fireworks MX's 10 files with MFC's shortened names, reopened on the desktop and
  (Chrome/Edge, with file handles kept in IndexedDB) in the browser ([behavior/opening-files.md](behavior/opening-files.md#open-recent))
- File > Revert: Fireworks MX's question, the file read again in the same window and zoom, undo
  history cleared ([behavior/opening-files.md](behavior/opening-files.md#file--revert))
- Tool options and each effect's last settings kept between sessions, as Fireworks MX keeps them;
  Defaults button in effect popups ([behavior/effects.md](behavior/effects.md#last-settings-and-defaults);
  settings of tools not yet built: Next, item 12)
- Opening flat images as Fireworks MX does: PNG, JPEG, GIF (animated GIFs as frames), BMP, TIFF,
  Targa, plus WebP, JPEG XL, AVIF and animated PNG ([behavior/opening-files.md](behavior/opening-files.md))
- Parameters panel (FireCraft, in Answers' place): Live Effect settings marked by Shift+click on
  their names, saved in the file (kept by a Fireworks MX re-save), symbols' parameters listed too
  ([behavior/effects.md](behavior/effects.md#parameters-firecraft); more: Next, item 23)

## Next

Rendering parity on real files is tracked in [parity.md](parity.md).

Other items keep their numbers.

1. **Paths, stage 2**: Modify > Combine Paths (Union, Intersect, Punch, Crop; Join and Split are
   done, [behavior/paths.md](behavior/paths.md#combine-paths-join-and-split)), Alter Path
   (Simplify, Expand Stroke, Inset Path), Freeform and Reshape Area, Knife, Redraw Path,
   Polygon/Star tool, and the Auto Shape tools that share the shapes' flyout in Fireworks CS (item 28)
   - The boolean core is there (`crates/doc/src/pathops`, from FirePixel's `fp-vector` pathops,
     used for emoji outlines); its node placement (0.005 px grid) is still to check against
     Fireworks MX. FirePixel's `pathops` also has compound shapes, Expand Stroke, Inset Path
     and Simplify to start the rest from
2. **Group members, the rest**: Group, Ungroup, Break Apart and Convert to Symbol work for members
   that share one group or mask (and the Layers panel lists, selects and drags them); members from
   different groups or masks still do nothing
3. **The Export Area tool** (the Crop tool, Lasso and Polygon Lasso are done)
   - **Transforming selected pixels**: the Marquee tools' W/H/X/Y only show the bounds today. In
     Fireworks MX (measured 2026-11-27) typing there scales or moves the pixels inside the marquee
     ("Transform" steps): they lift out, leaving a transparent hole, and float until the selection
     ends (moved over green and away again, the green was untouched). The same floating pixels
     serve Free Transform and the Scale/Skew/Distort tools on a marquee (now disabled).
   - **Moving selected pixels with Ctrl** (the user noticed, 2026-12-05): in Fireworks MX, with a
     Marquee, Oval Marquee, Lasso, Polygon Lasso or Magic Wand selection, Ctrl+drag inside the
     selection or Ctrl+arrow keys move the selected pixels within the same bitmap (FireCraft's
     drag and arrows move only the marquee today). Hovering over the selection with Ctrl held shows
     a cursor of its own (MX's cursor resources have an arrow with scissors beside the
     move-selection cursor, likely this one; confirm with `xcursor.py --dump`). Built on the same
     floating pixels as above; measure first: the undo step name, whether the hole is
     transparent, whether Ctrl+Alt+drag moves a copy, Shift+Ctrl+arrow's step (10?), and how a
     soft-edged (anti-aliased or feathered) selection lifts the pixels.
     Measured 2026-12-06 in bitmap mode with Ctrl held (FireCraft gives no temporary tool in
     bitmap mode until this is built; item 18's Pointer applies outside it):
     - With a marquee, the Marquee, Lasso and Magic Wand stay the active tool: over the selection
       the cursor is a black arrow with scissors, elsewhere the tool's own.
     - With a marquee, the other tools tried (Brush, Pencil, Eraser, Eyedropper, Paint Bucket,
       Hand, Zoom) show the Pointer as the active tool in the Tools panel: the scissors arrow
       over the selection, a "not allowed" sign elsewhere, where a drag does nothing.
     - With no marquee (just double-clicked), every tool tried, the Marquee too, shows the
       Pointer, its black arrow everywhere, and a Ctrl+drag moves the whole bitmap's pixels
       within it (the bitmap grew by the 30 x 10 dragged, its left and top unchanged).
     - Choosing a vector or web tool ends bitmap mode (done in FireCraft too:
       [behavior/selection.md](behavior/selection.md#bitmap-mode-and-the-exit-bitmap-mode-button)).
4. Blur/Sharpen/Dodge/Burn/Smudge (Rubber Stamp done 2026-12-26,
   [behavior/painting.md](behavior/painting.md#rubber-stamp)); the Paint Bucket's gradient and pattern fills;
   write `PCLv` for new paths so random brushes scatter the same in Fireworks
   - Investigate the Outline brush's soft-edge opacity (alpha remap 5) against Fireworks MX
     ([behavior/strokes.md](behavior/strokes.md), Not yet)
5. **Text**: text in a path (Fireworks CS), Fireworks MX's kerning quirks (no " A", an "St" Arial lacks; map them with MX under Wine, which reproduces Windows), synthetic bold like MX's (curves kept, narrower), Check Spelling (last).
6. **Fills**: the Gradient tool's exact behaviour against Fireworks MX
   - Pattern fills from JPEG patterns (smoke_fc.png, Bubbles): Fireworks MX redraws a pattern from its
     own Patterns folder, decoded by libjpeg; FireCraft's JPEG decoder (zune-jpeg) differs by up to 4
     levels on half the pixels (jpeg-decoder: 3). Also measure where Fireworks MX puts a new pattern's
     handles on an odd-sized object (FireCraft: on the half pixel)
7. **Optimize panel + Export, the rest** (done so far: [behavior/export.md](behavior/export.md); the
   color table with custom palettes, Load/Save Palette, Remove Unused Colors, the press-and-hold
   highlight, Show Swatch Feedback and Fireworks MX's palette order)
   - **Previews and export dialogs**: 2-Up/4-Up and Export Preview (the transparency eyedroppers and
     swatch feedback should work in their views too); Export Wizard; export in the background (the PNG
     optimizer's level 7 can take a while on large images, and the app waits for it)
   - **Optimize panel menu items not built**: Save Settings / Delete Settings (the Settings row's + and
     -, saved presets in an Export Settings folder), Optimize to Size, Sharpen JPEG Edges
   - **Color table**: Replace Palette Entry (Fireworks MX's palette menu: swap an entry for another
     color, measure in Fireworks MX how it differs from Edit Color); perhaps scroll the table to the hovered swatch (with a modifier key, so
     it doesn't jump while the pointer moves over the image)
   - Done after measuring in Fireworks MX (`probes/sort_edit_mx`): edits keep the palette (no switch to
     Custom), Sort by Popularity reorders an Exact file, Luminance by Rec. 709, Show Swatch Feedback
     is a preference ([behavior/export.md](behavior/export.md#the-color-table))
   - **Fireworks MX's own adaptive palette**: its color count (cone3 as PNG 8 Adaptive 256 with alpha:
     Fireworks MX 195 entries, FireCraft's median cut 256 with 10 unused), the order of a reduced
     palette (Fireworks MX's is unsorted, FireCraft's most used first), the small color shifts of its
     animated-GIF Adaptive (#00C000 to #00BD00), and a GIF with alpha ordered by the semi-transparent
     colors' own lightness before the matte (FireCraft: after); plus its dither pattern
   - More dither types, including ones that stay stable from frame to frame in animations (with
     "Maximize colors per frame" each frame has its own table)
   - GIF Loss (lossy LZW); Selective JPEG quality; animated WebP and AVIF export; AVIF in HDR
     (tone mapping when opened)
   - Per-slice optimize settings (with slices, item 9)
   - **16-bit colour (PNG 48/64 export)**: layers, effects and the renderer work in 8 bits per
     channel today (Precise colour math computes in `f64` but stores 8 bits between steps), so a
     16-bit export would only hold 8-bit values. Needs 16-bit (or float) images through the
     pipeline, 16-bit PNG/TIFF/PSD import, and a document setting
8. **Frames**: adding/removing/timing frames, onion skinning, animated GIF export; Tween
   Instances; button symbol states
   - **Layers across frames**: showing/hiding a layer in some frames only (read and saved, no UI
     yet); Fireworks MX's Layer Options dialog (Share This Layer in the Layers panel's options
     menu is done, [behavior/layers.md](behavior/layers.md#share-across-frames))
   - **Animation symbols**: playback, Modify > Animation, the Animate dialog, the Property
     inspector's fields and the motion path (shown and dragged) done
     ([behavior/symbols.md](behavior/symbols.md#animation-symbols)). Still to do: selecting an
     animation instance in its later frames, animations nested inside symbols
   - **Bitmap symbols, the rest** ([behavior/symbols.md](behavior/symbols.md#bitmap-symbols-firecraft-2026-12-30)):
     Blur/Sharpen/Dodge/Burn/Smudge on them; an Eraser for the paint only and one that
     restores the art; what is erased shown as erased in the Symbol Editor (only with a switch there to
     see the art whole: the user's rule)
9. **Web layer**: slices, hotspots, HTML export, rollovers (Behaviors panel)
10. Styles and URL panels; an opt-in **Fireworks CS6** save mode (reference: FirePixel's fp-fwpng)
11. Filters menu, the rest: Levels/Curves eyedroppers; check the menu's Sharpen strengths and
    filters on paths/text against Fireworks MX; Unsharp Mask's exact blur; Invert's soft-edge weight
12. **Remember last-used values across restarts, the rest**: done for the tool options that exist
    and for every effect's settings (`crates/ui-egui/src/tool_settings.rs`, see
    [behavior/effects.md](behavior/effects.md#last-settings-and-defaults)). When one of these is built,
    add its settings to `serialize_tools`/`parse_tools` (Fireworks MX's preference keys, as reference
    for what it keeps; values from the oracle prefix's `Fireworks MX Preferences.txt`):
    - **Blur and Sharpen tools** (item 4): size, edge, shape, intensity, blend mode, pressure options
      (`BlurTool*`, `SharpenTool*`: `Diameter`, `SoftEdge`, `IsCircle`, `StampSpacing`, `Intensity`,
      `BlendMode`, `PressureAffectsSize`, `PressureAffectsIntensity`)
    - **Dodge and Burn tools** (item 4): size, edge, shape, exposure, range, pressure options
      (`DodgeTool*`, `BurnTool*`: `Diameter`, `SoftEdge`, `IsCircle`, `StampSpacing`, `Exposure`,
      `Range`, `PressureAffectsSize`, `PressureAffectsExposure`)
    - **Smudge tool** (item 4): size, edge, shape, pressure, blend mode, Use Entire Document, Smudge
      Color and its colour, pressure options (`SmudgeTool*`: `Diameter`, `SoftEdge`, `IsCircle`,
      `StampSpacing`, `Pressure`, `BlendMode`, `UseEntireDocument`, `FingerPaint`, `FingerPaintColor`,
      `PressureAffectsSize`, `PressureAffectsPressure`)
    - **Eraser's spacing and pressure options**, once the Eraser has them (`EraserToolStampSpacing`,
      `EraserToolPressureAffectsSize`, `EraserToolPressureAffectsOpacity`)
    - **Paint Bucket and Gradient tool's own settings**, once they're separate as in Fireworks MX
      (`FillTool*`/`GradientTool*`: `FillsSelection`, `Opacity`, `BlendMode`, `PreserveAlpha`,
      `Tolerance`); today both share the tool options' paint settings
    - **Polygon/Star tool** (item 1): sides, polygon or star, automatic angle, spikiness
      (`PolygonToolSides`, `PolygonToolIsStar`, `PolygonToolIsAuto`, `PolygonToolSpikiness`)
    - **Freeform tool** (item 1): Push/Pull size and pressure, Reshape Area size, strength and
      pressure, preview (`FreeFormPushNPull*`, `FreeFormGrav*`)
    - **Crop tool's constraint**, once it has one (`CropTool_Constraint`, `CropTool_Horiz`,
      `CropTool_Vert`)
    - **Modify > Alter Path and Select menu amounts** (item 1 and later): Simplify, Expand Stroke,
      Inset Path (`SimplifyAmount`, `Expand*`, `Inset*`); the marquee commands keep theirs
13. JavaScript API compatibility for `.jsf` commands (Commands menu)
    - `fw.selection` can hold hidden objects, which Fireworks MX's UI never selects (picking one
      shows it). Flatten Selection already does what Fireworks MX does with them
      ([behavior/objects.md](behavior/objects.md#flatten-selection)); check other commands then.
14. **Opening and importing other applications' files**, in this order:
    1. **Photoshop (PSD)**, highest priority: layers as bitmap objects with names, visibility,
       opacity and blend modes; layer groups; text layers as editable text where possible
       (otherwise their pixels); masks. Measure what Fireworks MX makes of a PSD with the oracle
       first.
       Later, with layer styles (low priority): read Photoshop `.pat` pattern files from a folder
       set in Preferences, so PS Live Effects' Pattern Overlay draws the real pattern by its ID
       and can offer a picker. Files store only the pattern's name and ID, and CS6 reads the
       pixels from its own `Required/Default Patterns.pat`
       ([behavior/ps-live-effects.md](behavior/ps-live-effects.md#not-matched-yet)).
    2. **Illustrator (AI)**: paths, fills and strokes from PDF-based `.ai` files (and the older
       PostScript ones), as Fireworks' vector import does.
    3. **FreeHand (FH)**: FreeHand documents' paths, text and layers (FreeHand 8-11; Fireworks MX
       imports them).
    These open as documents and also come in through **File > Import** (not built yet; placing an
    image on the canvas with a click or drag, as in Fireworks).
15. Adopt more `craft-libs` crates (craft-ui docking/tabs, craft-keymap, craft-settings) for suite
    consistency; GPU canvas
16. **Bevel Boss profile editor**: the Live Effects dialog for Eye Candy's Bevel Boss edits every
    setting but the bevel profile (`BEvl`, `Bevel: n/x y f/...`) and Darken Deep Areas (`Drkn`).
    Add a curve editor like Eye Candy's (draggable points, add/remove, its preset profiles) with a
    live preview, each point toggling sharp/smooth (the third number per point, 1 = sharp). How
    profiles are drawn is measured (pieces split at sharp points, the polynomial through each,
    clamped; see [behavior/plugins.md](behavior/plugins.md))
17. **Exact fill edges in Precise colour math** (the user's idea, 2026-11-24): Fireworks MX samples
    fills 4 x 4 (edges move in quarter pixels; [behavior/paths.md](behavior/paths.md#fill-anti-aliasing)),
    so a rectangle 20.1 wide gets no partial pixel although W shows 21. In Precise documents, compute
    each pixel's exact covered area instead, rounded once (20.1 wide: a 10% edge, alpha 26; 20.5: 128):
    the same model as MX's sampling without its quantization, as Precise does for effects. Classic
    documents (all files opened from Fireworks) keep the bit-exact 4 x 4 rasterizer, so parity doesn't
    move.
    - An area-accumulation rasterizer (about as fast as 4 x 4 sampling) with even-odd and non-zero
      rules, used by `stroke_fw::fill_coverage` when the document is Precise: plain and feathered
      fills, and the Inside/Outside stroke clip (so a stroke's clip meets the fill's exact edge).
    - Overlapping contours: where edges of two contours cross the same pixel, the average winding
      can't tell where each lies (A on the left half, B on the top half: even-odd should be 50%,
      averaging gives 0%; non-zero 75% vs 100%). Detect those pixels and sample them densely
      (16 x 16) instead. MX's per-contour byte XOR for even-odd paths stays Classic-only.
    - Not changed: stroke stamping (Fireworks' brush engine places tips in 1/16-pixel steps) and
      hard edges (one sample at each pixel's centre).
    - Note: Fireworks MX redraws vector paths itself, so a Precise document's soft edges look like
      its 4 x 4 ones when opened there (as Precise effects already differ slightly).
    - Tests: exact-area values (20.1 -> 26, 20.5 -> 128, a diagonal edge against its analytic area,
      the overlap pixels above) and Classic renders unchanged (MX probes and parity).
18. **Tool cursors for the tools not built yet** (the built tools have theirs: lookalikes drawn from
    shapes in `crates/ui-egui/src/cursors.rs`, never Fireworks' artwork). Seen in Fireworks MX
    over the canvas, 2026-11-26; give each tool its cursor when it's built:
    - **Blur, Sharpen, Dodge, Burn, Smudge** (item 4): no pointer, the tip's outline in the
      selection blue, as the Brush and Eraser (`tip_outline` in canvas.rs)
    - **Freeform and Reshape Area** (item 1): an arrow with a small ring beside it (and the tool's
      size circle while it pushes or pulls)
    - **Knife** (item 1): a "not allowed" sign (a circle with a bar) when no path is selected; a
      blade over a selected path
    - **Slice and Hotspot tools** (item 9): the marquee's thin cross (`Cur::Marquee(Badge::None)`)
    - **Polygon/Star tool** (item 1): the thin cross, as the Rectangle and Ellipse
    - Modifier behaviours behind some of MX's cursors (Ctrl's temporary Pointer or Subselection
      tool is done: [behavior/objects.md](behavior/objects.md#selecting)): **Alt**'s Eyedropper with
      the Brush, Pencil, Line, Paint Bucket and Gradient tools is done too (2026-12-27,
      [behavior/painting.md](behavior/painting.md#picking-colors)).
19. **File > Save a Copy...**: save the document to another Fireworks PNG while it stays as it is
    (same file name, unsaved changes still marked, Save still going to its own file). Measure
    Fireworks MX first: the name it suggests, whether the copy joins Open Recent, and what it does
    when the copy is given the document's own file name. On the desktop through the save dialog,
    in the browser as a download or the file picker, like Save As.
20. **Done 2026-12-06** ([behavior/objects.md](behavior/objects.md#moving), plus Ctrl+Alt+arrow keys
    moving one screen pixel). **Ctrl for sub-pixel Pointer drags** (the user's request, 2026-11-28): with the Pointer
    tool itself, Ctrl during a drag moves by the exact offset instead of whole pixels (live and
    on release, `canvas.rs`), as Ctrl does with the Scale, Skew and Distort tools; Ctrl+Alt+drag
    still duplicates, sub-pixel. Not for a temporary Pointer (Ctrl held with another tool, item
    18), whose Ctrl is taken. Ctrl's temporary tool is chosen when the drag starts, so Ctrl
    pressed mid-drag while adding a rectangle or ellipse stays sub-pixel.
21. **Line tool on whole pixels, Ctrl for sub-pixel** (the user's request, 2026-11-28): the Line
    tool never snaps (`shape_points` and `add_line` in canvas.rs take the exact pointer position),
    unlike the Rectangle and Ellipse tools. Measure Fireworks MX first: where its Line tool puts
    the endpoints (pixel centres, grid lines or unsnapped) and whether that depends on the stroke
    (a 1-pixel line is crisp along pixel centres, not grid lines). Snap the same way, show the
    snapped line while dragging, and let Ctrl mid-drag draw exactly at the pointer, as with the
    Rectangle and Ellipse tools; document it in [behavior/paths.md](behavior/paths.md).
22. **Shrunk instances, the rest** (the user's report on bolBadge.png, 2026-12-06): shrinking now
    averages with a stretched cubic ([behavior/symbols.md](behavior/symbols.md#shrunk-instances-2026-12-06)).
    Scaled without a turn, instances match Fireworks MX since 2026-12-24 (`shrink_probe`). Still to
    measure: turned instances and bitmaps scaled themselves (Scale tool). (Instances follow the
    Interpolation preference now, and the parity report takes each reference's setting from
    `interpolation.txt`.) Image Size (`resize_image`) still samples without averaging when
    shrinking: measure it against Fireworks MX too.
23. **Parameters, the rest** (the user's design, 2026-12-10; the first part is done): object
    properties as parameters (opacity, blend mode, fill and stroke color, stroke size) by
    Shift+click on their names in the Property inspector; an Add button in the panel, then click
    any control to add it; Levels (pick one of a label's numbers, per channel) and Curves (decide
    how a parameter follows a point that is added, moved past another or deleted); later,
    parameters shared by several objects (made by hand, never automatically).
24. **Revert and Open Recent in every browser** (the user's report from Firefox, 2026-12-19). Both
    read the file again through a file handle, which only Chrome and Edge give, and only for files
    chosen in their file window. So both stay grayed in Firefox and Safari, and for files dropped
    on the page in any browser; Open Recent's tooltip then says "No files opened or saved yet",
    which is wrong. Proposals, to investigate before choosing:
    - **A. FireCraft's own copy, for Revert**: keep the bytes of each open document as it was opened
      or last saved, and revert to those. Either in memory (gone on reload, as the documents are)
      or in IndexedDB. To find out: the memory large files cost, and whether the `File` the page
      was given can be read again instead while the file on disk hasn't changed.
    - **B. Copies kept for Open Recent**: the last 10 files in IndexedDB, as downloaded fonts are.
      To settle: the menu has to say that it opens a copy and from when ("copy from Dec 19"), since
      the file may have changed since; a size limit (about 50 MB a file?) and what happens when the
      browser's storage is full or cleared; privacy on a shared computer (Clear Recent Files deletes
      the copies; perhaps a preference to keep none).
    - **C. Handles for dropped files** in Chrome and Edge (`DataTransferItem.getAsFileSystemHandle`):
      the real file again, so no copy is needed there. To find out: how to get at it beside eframe's
      own drop handling.
    - **D. Only explain**: leave both grayed, with a tooltip saying that this browser can't open
      files again. The least work, and the fallback where nothing can be stored (private windows).

    Suggested: A and B only where there is no handle, plus C, so Chrome and Edge keep opening the
    real file; D's tooltip can come first. A is small and useful without B. Try each in Firefox,
    Safari and the legacy build.
25. **Every shared Windows font in the list from the start** (Chrome and Edge, 2026-12-19). Chrome
    lists Gill Sans MT Condensed as Gill Sans MT, style Condensed, though its file names a family of
    its own, so it appears only once Gill Sans MT has been loaded. On the user's Windows 11 the same
    goes for Gill Sans MT Ext Condensed Bold, Rockwell Condensed and Extra Bold, Tw Cen MT Condensed
    and Condensed Extra Bold, and Berlin Sans FB Demi. Chrome's names alone don't tell these from real
    styles (Arial Black, Segoe UI Light); the files do.
    - Proposal: after the list is shown, read in the background, one at a time, the fonts whose full
      name isn't their family's plain, bold or italic one, and correct the list, as
      `unclearFamilies` already does for families without a plain font (about 55 more fonts, 140 MB,
      mostly a few large Asian ones).
    - Cost, measured in Chromium 156 on Linux: 500 fonts, 793 MB, took 1.3-1.5 s, files probably in
      the system's cache. So 140 MB should take well under a second there; a slow disk is untested.
    - Reading only the names isn't possible: `FontData.blob()` gets the whole file, and even a slice
      of 64 bytes takes longer the larger the font is.
    - To find out: the time in Chrome on Windows after a restart (nothing cached). If it's slow, keep
      the names in IndexedDB by PostScript name and read only new fonts.
26. **Done 2026-12-22** ([behavior/text.md](behavior/text.md#font-list); `font_picker::offered`, not yet
    seen on a Mac). **Hide macOS's internal fonts in the font list** (for the next version, after 0.5.3). On a Mac
    about 80 of the 379 families start with a dot (".SF NS Mono", ".Aqua Kana"; the smoke test's
    log, 2026-12-19). Mac programs hide these, but FireCraft lists them all, at the top. Leave them
    out of what is offered (`font_names` in `crates/ui-egui/src/lib.rs`: the font list and Missing
    Fonts), also when they come from a Fonts folder in the browser. Text that names one still
    uses it, and so does borrowing characters. Keep them in the `FIRECRAFT_REPORT` log.
27. **Documents with 500 layers or more** (GitHub issue 3). Measured 2026-12-20 with 500 layers of one
    object each (`crates/engine/examples/many_layers_timing.rs`, release): opening 46 ms, moving an
    object and redrawing 6 ms, an undo step's copy 4 ms. In the app (debug build,
    FIRECRAFT_PROFILE=1) the panel dock takes 17 ms of every update, also when only the mouse moves
    (under 5 ms with 50 layers): the Layers panel lays out every row, seen or not.
    - Done 2026-12-21 (debug build, the mouse moving over the canvas; FIRECRAFT_PROFILE=all prints
      every update's parts): the Layers panel lays out only the rows in view, the rest keep their
      room (the dock: 500 layers 15.2 ms to 1.7, 2000 layers 66 ms to 4.1); and the object under
      the pointer is found without testing the ones below it (the canvas at 2000 layers: 15 ms to
      0.5).
    - Open: a pointer over no object still tests every one (2000 layers: 8 ms in a debug build);
      measure again with a real document (effects, large bitmaps, symbols); saving 500 layers takes
      0.6 s in a debug build.
28. **Auto Shapes** (GitHub issue 3; Fireworks MX 2004 and later, not in MX). Other shapes (the Auto
    Shapes panel's, or ones people wrote) keep their group and stored rendering, not editable.
    **All 13 in the tools' flyout are done**
    ([behavior/auto-shapes.md](behavior/auto-shapes.md)); CS6's Alt-drags measured and built
    2026-12-21. A file carries each shape's own JavaScript, control points and values
    (`ISSv`, [fireworks-png-survey.md](fireworks-png-survey.md)).
    - Starting point: FirePixel's shapes (v0.2.24, `crates/fp-script/src/autoshape`, Apache-2.0; its
      own scripts in a JavaScript engine, boa, with a small shape runtime, not item 13's whole API).
      Compared with CS6 2026-12-20 by one script run in both (`~/Documents/work/probes/auto_shapes/`),
      each shape inserted at its default size and each control point dragged by 17, 11:
      - Inserted: 12 of 13 outlines the same (Spiral up to 0.6 px off), every control point in place.
      - Dragged: 26 of the 40 drags CS6's script call could run are the same. Off: Arrow's, L-Shape's,
        Pie's, Rounded Rectangle's corners (0.9 px), Smart Polygon's and Spiral's. CS6's call fails
        for Connector Line, Doughnut, Measure Tool and most of Pie: measure those with the mouse.
      - CS6 opens its shapes as Auto Shapes but can't edit them (all 13 fail): the script in the file
        calls helpers (`SS`) that aren't in it.
      - Shapes made by CS6, edited by FirePixel with Adobe's script from the file: 11 of 40 the same.
    - Decided 2026-12-20 (the user): FireCraft draws the 13 itself, with no JavaScript engine; shapes
      outside them can become editable with item 13's JavaScript.
    - Measured and ready to build from (`drags/` in the probes): Arrow, Arrow Line, the three
      Rectangles, L-Shape, Smart Polygon, Spiral. Still to measure with the mouse: Connector Line,
      Doughnut, Measure Tool, Pie.
29. **Fonts folders in the browser, the rest** (the user, 2026-12-22; Safari and Firefox, and
    Chrome or Edge when a folder is dropped). Choosing the folder again re-imports it whole: every
    file is stored again (826 MB for a Mac's), and one folder replaces the other.
    - Re-import only what changed: compare each file with the kept copy (path in the folder, size,
      modified date), store new and changed files, drop removed ones, and reuse the names already
      read for the rest. Coming back after installing one font then stores that one file.
    - More than one Fonts folder: add folders instead of replacing, and remove one in Preferences
      (its kept copy goes too). Fonts installed by the user aren't in the system folder the steps
      name: macOS puts them in `~/Library/Fonts` (`/Library/Fonts` for all users), Windows 10 and 11
      in the user's own `AppData\Local\Microsoft\Windows\Fonts`. The steps should offer those too.
30. **ICO export: hand-tuned small sizes** (the user, 2026-12-26), so that a 512 x 512 icon can have a
    16 x 16 drawn pixel by pixel. Until then only Full size is checked at first: a size that is just
    shrunk adds nothing most programs don't do themselves. Opened icons already have a page for each
    size; the export could use a page's own picture where its size matches.
31. **Cursors (`.cur`), opening and export** (the user, 2026-12-26). The same file as an icon but for
    type 2 in the header and a hotspot for each size, x and y from the top left, in the directory's
    fields for planes and bits per pixel, so most of `icon.rs` and `export/ico.rs` carries over. New:
    showing and setting the hotspot, and keeping it in the PNG. To mind when opening: a Targa can start
    with the same bytes (`00 00 02 00`), and classic cursors invert the screen where the mask is set
    and the color isn't black. Small cursors need item 30's hand-tuned sizes too. Animated cursors
    (`.ani`) are another container, not part of this.
32. **Long exports in the browser: in the background, with Cancel** (the user, 2026-12-26). The PNG
    optimizer does this since 2027-01-01 ([behavior/export.md](behavior/export.md)). Left: the other slow
    formats (AVIF, whose Preview then needn't wait for the mouse button), which still freeze the page,
    and several workers at once. With those the optimizer's level 7 can come to the browser version,
    which has 6.5 until then: each worker can try some of the filters.

## When needed

- Keep FireCraft-only document settings (Precise colour math, pixel-correct perspective, WebP/JPEG XL/AVIF
  export settings) through a Fireworks MX re-save, which drops them today: a disabled Hue/Saturation
  effect on a hidden carrier object survives (tested; recipe and rules in
  [fireworks-png.md](fireworks-png.md#data-that-survives-a-fireworks-mx-re-save-tested-2026-11-10)).

## Lowest priority

- **Interpolation per symbol instance in the Property inspector** (the user's request,
  2026-12-07): a dropdown (Bicubic, Bilinear, Soft, Nearest Neighbor, and "Preference") to set
  the selected instances' own Interpolation at any time, an undo step. The data is there already:
  each instance's `interpolation` (`ElementKind::Instance`), saved as FireCraft's `FCIi`
  ([fireworks-png.md](fireworks-png.md#firecraft-extensions)); for now it is set only from the
  preference, at save.

- **Real blends for the modes Color Fill draws as Normal** (the user's idea, 2026-12-24; not for
  now): Linear Dodge, Vivid Light, Linear Light, Pin Light and Hard Mix fill as Normal in
  Fireworks CS6, and FireCraft copies that ([behavior/effects.md](behavior/effects.md)). An
  option could draw them (or further modes) properly without changing how CS6's files look: off
  unless chosen, never turned on by opening a file, and marked with a FireCraft key in the effect
  like `firecraft_blend`. CS6 would still draw such a fill as Normal, and MX and CS6 are expected
  to drop the mark when they save, as they do `firecraft_blend`. The formulas are there already
  (`BlendMode`, used for objects).

- **Editing in Preview as Fireworks MX allows it** (the user's report, 2026-12-11: they kept
  working in Preview after using the Optimize panel and took the missing marching ants for a
  bug). FireCraft lets every tool work in Preview, unseen. Fireworks MX, measured 2026-12-11
  (`probes/preview_mode_mx`; the probe has a vector rectangle, a bitmap and a selected path):
  - Over the Preview canvas, every tool except the Pointer, Subselection, Hand and Zoom shows
    the "not allowed" cursor, and a click or drag does nothing. That includes the Eyedropper,
    Marquee, Magic Wand, painting tools, Text, shape tools, Pen, Knife, Crop, Hotspot and
    Slice. The cursor is a circle about 14 px across, black outline, white inside and a black
    diagonal bar from top right to bottom left, centred on the pointer, in a 32 px cursor. Draw a
    lookalike; don't copy MX's. Scale wasn't tested with something selected (it was greyed).
    Choosing a tool doesn't switch back to Original.
  - A Pointer or Subselection click selects the clicked color's swatch in the Optimize panel's
    color table and deselects every object. A drag moves nothing. Hovering an object shows no
    red highlight.
  - The selection stays (the window title still says "(3 objects)" or "(Bitmap)", and the
    Layers panel still highlights the rows), but nothing marks it: no object boxes and no
    marching ants. FireCraft already hides those in Preview.
  - Select All, keyboard nudges (Shift+arrows) and the menus still work in Preview: Edit (Cut,
    Copy, Clear, Duplicate, Clone, Crop Document) and Modify (Flatten Selection, Group...) stay
    enabled. The Preview is exported again after each change.
  - Hand and Zoom work as in Original.

  To do: the not-allowed cursor and no action for the blocked tools, and the Pointer and
  Subselection click picking a swatch. Keyboard and menu editing stay, as in MX.

- Customizable panels as in Fireworks MX: drag panels out to float, regroup them (the panel
  options menu's "Group ... with", "Rename panel group"), and keep the layout between sessions.
  Today the dock's groups are fixed (Align is a tab of "Optimize and Align", as in a fresh MX).
- Infinite Symbol Editor canvas (as in later Fireworks): render only the visible region. For
  now the editor's canvas has room all around the symbol (at least its own size), recomputed
  each time the symbol is opened.
- Paste position from FireCraft into Fireworks MX: Fireworks ignores the position stored in the
  "PNG" clipboard data (its own included) and keeps it only from its private "Fireworks Internal
  Clipboard Format 3.0" (served through OLE). Decoding that format (dump it Windows-side and analyse
  it) would let FireCraft write it too. See [behavior/clipboard.md](behavior/clipboard.md).
- Edit > Paste into a new document: File > New is sized from the clipboard (done 2026-11-16).
  Fireworks MX's "resample the pasted image?" prompt isn't there: FireCraft never resamples.
- "Send to Photoshop / Illustrator / Flash / Dreamweaver", Launch and Edit, FrontPage roundtrip:
  menu entries may exist but integrations are out of scope.
