# Opening files (Fireworks MX behaviour, measured)

File > Open (and drag and drop, and files named on the command line) reads a Fireworks PNG as an
editable document and any other image as a flat document. Code: `crates/io/src/formats.rs`, tests
in the same file.

## Formats

| Format | Signature | Fireworks MX | FireCraft |
| --- | --- | --- | --- |
| Fireworks PNG | PNG with Fireworks chunks | editable | editable ([fireworks-png.md](../fireworks-png.md)) |
| PNG | `\x89PNG` | flat | flat; **animated PNG** as frames |
| JPEG | `FF D8 FF` | flat | flat, turned upright by its EXIF orientation |
| GIF | `GIF87a` / `GIF89a` | flat; animated GIFs as frames | the same |
| BMP | `BM` | flat (rejects BMP v4/v5 headers) | flat, all header versions |
| TIFF | `II*\0` / `MM\0*` | flat (misreads 16-bit TIFFs) | flat, 16-bit read correctly |
| Targa | none (`.tga` name, or v2 footer) | flat | flat |
| WebP | `RIFF....WEBP` | — | flat; animated WebP as frames |
| JPEG XL | `FF 0A` or the `JXL ` box | — | flat, colour-managed to sRGB; animations as frames |
| AVIF | `ftyp` box with `avif` or `avis` | — | flat, colour-managed to sRGB (HDR isn't tone-mapped); image sequences as frames |
| ICO | `00 00 01 00` | — | each size on a page of its own |
| Photoshop | `8BPS` | opens (not measured yet) | not yet: a message says it's on the roadmap |
| Illustrator, FreeHand | `.ai` (PDF/PostScript), `.fh*` | opens (not measured yet) | not yet: same message |

A JPEG, GIF or other non-PNG document is never saved over its file: Save asks for a name, with the
extension changed to `.png`, as Fireworks MX does. Saving a document opened from a flat PNG writes
the Fireworks PNG over it (Fireworks MX's behaviour here isn't measured yet).

## What Fireworks MX makes of a flat image

Measured with a copy of `tools/fwmx-oracle/fw_inspect.sh` that also logs each frame's elements, the
frame delays and the resolution, on 60×40 probes written by ImageMagick (2026-11-10):

- **PNG, JPEG**: layer "Background" with the image as a bitmap at 0,0, an empty "Layer 1" above it,
  then the Web Layer. "Layer 1" is current.
- **TIFF, Targa, BMP**: only "Background" (and the Web Layer).
- **Canvas**: transparent (`BGCi = 00ffffff`).
- **Resolution**: JPEG's JFIF density (300 → 300 pixels/inch); TIFF's XResolution (200 → 200);
  PNG's `pHYs` is shown in **pixels/cm** (5905 px/m → 59.05 pixels/cm, `RSUi = 1`; FireCraft:
  150 pixels/inch, the whole number it stands for); a BMP's as whole pixels/inch,
  72 when it has none; Targa opens at 72. More in [resolution.md](resolution.md).
- Fireworks MX ignores EXIF orientation (phone photos open sideways); FireCraft applies it.
- Fireworks MX refused the BMPs ImageMagick writes by default (v5 header, 24- and 32-bit) with
  error -2147216341, and opened a BMP3 file. FireCraft reads both.
- TIFFs and BMPs keep their format for export, as in Fireworks MX (2026-12-26): TIFF 8/24/32, BMP
  8/24, with a palette Exact. Palette TIFFs of 1, 2, 4 and 8 bits open too.
- Icons (FireCraft only, `crates/io/src/icon.rs`): a page for each size, the largest first, named
  "48 x 48"; an icon with one size has no pages. Of several pictures of one size, the one with the
  most colors. The alpha of a 32-bit picture counts, and its mask only if the alpha is the same
  everywhere. The document exports as ICO with the sizes it had. Every size is then made from the
  page shown, not from the other pages. Cursors (`.cur`) don't open.
- A 16-bit TIFF opened with wrong colours in Fireworks MX (green 183 where the file has 124);
  FireCraft decodes it as other readers do.

Pixels: FireCraft's renders equal Fireworks MX's re-saves exactly for PNG, BMP, Targa and every
GIF probe (and `anim2.gif`); JPEG within 1 level on 60 of 2400 pixels (decoder rounding).

## Animated GIFs

- **One frame**: layer "Layer 1" (not "Background") with the picture; frame delay = the GIF's
  (0 when the file has none).
- **Several frames**: one Fireworks frame per GIF frame, delay = the GIF's delay (both in 1/100 s),
  on a layer named **"GIF"**. How each frame's picture is cut depends on the disposal:
  - every frame **cleared to the background** afterwards: each frame's own picture at its own
    position and size (e.g. a 20×10 bitmap at 30,20);
  - every frame **kept** (disposal "none"/unspecified), **an opaque, full-size first frame and
    later frames changing only part of the canvas** (the box around their rectangles is smaller
    than the canvas; the transparency flag doesn't matter):
    a shared-across-frames **"Background"** layer holding the first frame, and on "GIF" each
    frame's picture cropped to the area the later frames change (the union of frames 2..n:
    a 45×15 bitmap at 5,20 in every frame, frame 1's included). The canvas becomes the GIF's
    background colour, opaque (`BGCi = ffffffff` for white);
  - anything else (a transparent or smaller first frame, "restore to previous", mixed
    disposals, or later frames covering the whole canvas, as in `tubes.gif`'s 103 full 500×500
    frames): the first frame's own picture at its position, then each later frame as the whole
    animation shows it at that point, full size. Measured on `ref_fw_images/anim2.gif` (495×228
    screen, frames growing from 167×221 to 489×221 at 5,4, the last one cleared): a 167×221
    bitmap at 5,4, then three 495×228 bitmaps.
- Canvas transparent, except in the Background case above.

The probes: `anim.gif` (white 60×40 first frame, then 20×10 and 10×10 patches, disposal none),
`animbg.gif` (the same with disposal background), `tk.gif` (transparent first frame, disposal
none), `prev.gif` (second frame "restore to previous"); 2026-11-15 also full-size later frames
(all of them, or one then a patch: no Background layer) and a first frame with the transparency
flag set but unused (a Background layer as without it).

## Formats Fireworks MX doesn't open

Animated PNG, animated WebP, JPEG XL animations and AVIF image sequences become full-size frames on one layer named after
the format ("PNG", "WebP", "JPEG XL", "AVIF"), like the last GIF case. Still images follow the PNG/JPEG
layout (Background + Layer 1).

`ref_fw_images/minions_banana2.webp` (lossy colour with a separately compressed, pre-processed
alpha channel) decodes as libwebp does: alpha identical everywhere, colour identical on every
visible pixel, semi-transparent edges included.

JPEG XL is checked against the libjxl conformance references: `alpha_triangles` exact,
`grayscale` within 1 level, `cafe` (ICC profile) within 2 levels of the reference converted to sRGB.

AVIF (`crates/io/src/avif`; `rav1d` decodes, the container reader started from FirePixel's) is checked
with files of ffmpeg's libaom encoder (`crates/io/testdata/avif`, 2026-12-26): RGB is identical to
ffmpeg's decoding, 4:4:4 within rounding, and 4:2:0 and 4:2:2 (8, 10 and 12 bits) a little closer to the
original picture than ffmpeg's. Tiles, transparency, crop, rotation and mirroring are applied.
Not yet: HDR tone mapping (PQ and HLG files look flat), transparency stored at another size.

## Open Recent

File > Open Recent lists the last 10 files opened or saved, newest first (Fireworks MX's MFC recent-file
list: `LoadStdProfileSettings(10)` in Fireworks.exe). Names are shortened as MFC's `AbbreviateName` does
with Fireworks MX's 30 characters: the volume (drive and first folder, or `\\server\share`; `/home` on
Linux), `\...` and as many of the last folders as fit, or just the file name (the full path is in the
tooltip). A file that can't be opened is dropped from the list, as MFC does; one already open is brought
forward. FireCraft adds Clear Recent Files. The list is kept with the preferences (`firecraft.recent`).

In the browser only files picked with the file picker of Chrome and Edge (which gives a file handle) can be
reopened: their handles are kept in IndexedDB (`firecraft-recent`), and the browser may ask again for
permission to read the file. Other browsers' uploads and dropped files don't appear. Revert has
the same limit. Ways around it: [roadmap](../roadmap.md), Next, item 24.

## File > Revert

Measured in Fireworks MX on 2026-11-27:

* **Grayed** while the document has no changes (as Save is), and for an untitled document that was
  never saved, even with changes.
* Choosing it asks **"Revert to the last saved version of "probe.png"?"** (a question mark icon,
  OK and Cancel).
* OK reads the file again: the drawn rectangle was gone, the Layers panel listed the file's
  objects, and the **undo history was empty** (Edit showed Can't Undo). The window stayed where it
  was, at the **same zoom** (150%) and scroll position.

FireCraft does the same (`FireCraftApp::revert`, `Session::revert`): Revert is enabled when the
document has changes and its file can be read again (a path on the desktop, a kept file handle in
the browser), reads it, and replaces the document in its window with no undo history. A crop box,
9-slice or transform edit and text being edited on it end; Symbol Editors open on the document
close; its fonts are checked again as when it was opened. In the browser the file is read
asynchronously and the revert happens when it arrives. A document opened from a JPEG, GIF or other
flat file reverts to that file.

## Closing with unsaved changes

Measured in Fireworks MX on 2026-12-30 with four documents open, the third unchanged:

* **Closing a document** that has changes asks **"Save changes to four.png?"** (Yes, No, Cancel; Yes is the
  default, Escape is Cancel).
* **Exit** asks the same about each changed document, one at a time, in the order they were opened (not the
  active one first), and brings each to the front. Unchanged documents are skipped.
* **Yes** saves at once. **No** only counts for that attempt: the document stays open, and after a later Cancel
  it's still marked as changed and is asked about again at the next Exit.
* **Cancel** stops quitting: every document is still open, the last one asked about in front.

FireCraft does the same (`crates/ui-egui/src/closing.rs`) for File > Close, its shortcut, the close buttons of
tabs and document windows, Exit, the main window's close button, and Quit in macOS's app menu (Cmd+Q) and
Dock. Text being typed and a paused stroke are finished first, so they count as changes. Closing also stops if
the save fails or its file dialog is cancelled. Closing a changed document in the background returns to the
document that was active (not compared with MX). Symbol Editors don't ask: their changes are already in their document. The
question has a title (Quit FireCraft, or Unsaved Changes for one document) and blocks the rest of the window
without darkening it, so the document stays easy to see (the user, 2026-12-30).

In the browser, closing a document asks the same. Closing the tab, reloading or leaving the page with unsaved
changes brings up the browser's own question (`beforeunload`, since 2026-12-30), whose wording and buttons
FireCraft can't choose; browsers skip it if the page was never clicked or typed in.

macOS's Quit ends an app through `applicationShouldTerminate:`, not through its window. winit turns that
into an ordinary close request only when asked (`with_close_requested_on_terminate`).
