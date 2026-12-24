# Text

The engine is `crates/text`, adapted from FirePixel's `fp-text` (fonts, layout, rasterising). Text objects are
stored as Fireworks' `TXTv`: the block (`LFT`..`BOT`), the first run's attributes, then `TFSv` with attribute changes
before each `TRN` string.

Files saved by Fireworks CS differ: `TFTi` gives the kind of block (0 point text, anchored at its first baseline by
`LFAf`/`TOAf`; 1 a wrapping block given by `LFAf`..`BOAf`; 2 and 3 text on or in a path, shown but not editable yet),
`FONs` is the family and `CFTs` and the runs the PostScript name, and `DTAv` holds its own copy of the story, dropped
when the text is edited. With the same font, point text re-renders to within 0.1% of Fireworks CS's stored image.

Fireworks MX's blocks have their own line model, whatever the font: each line is an em box with its baseline 80% of the
way down, so the first baseline is `top + 0.8 × size` and the block ends one em below the last line's top. Measured on
every MX-made object in the reference files whose font is available: after this the vertical offset from MX's stored image
is 0, across Arial 10-12, Prototype 18, Trebuchet MS 36 and MoolBoran 59-200, whose ascents differ widely. New text uses
it too; blocks from Fireworks CS records keep CS's rule (first baseline at the font's own Latin ascent).

MX keeps a text object's move in its matrix (`MTXv`) and leaves the block where it was typed. A plain move is applied to the
block on opening and cleared on save, which MX reads as the same position. Any other matrix (scale, rotation, skew,
distortion) stays with the text, as in MX: the block and its formatting are untouched, Scale/Skew/Distort/rotate add to
the matrix, and the text is drawn through it (glyph outlines transformed; a perspective matrix bends the flat drawing).
Editing works in the block's own space: clicks go through the inverse, and the outline, selection and caret through the
matrix. Checked both ways with MX (rotated 30°, scaled 1.5×0.7, skewed, distorted Arial 24): FireCraft draws MX's objects
in place (shift 0, the remaining difference is anti-aliasing), and MX redraws FireCraft's at the same place.
Fireworks CS's records have the same matrix (CS6, measured 2026-12-24), but a plain move changes the block, and an even
scale changes the font size, with what is left over in the matrix. Until then FireCraft ignored it: such a text lost its
scale or turn when it was edited.

## Stored image first

A text object shows the image saved with it (`IMGv`) until it is edited, so a file looks as it was saved whatever
fonts are installed. Editing draws into that same image, and the rest of the renderer doesn't know the difference.
An unedited object keeps Fireworks' record on save, apart from its position. The stored image already shows the object's Live
Effects (Fireworks draws them into it), so they aren't applied again until the text is drawn afresh; changing
its effects does that ([effects.md](effects.md)).

A text saved without its image (Fireworks always writes one; probes and other programs may not) is drawn when the
document opens, where the file puts it and in a replacement font if its own is missing; that isn't an edit. Until
2026-12-14 such text didn't show at all, and couldn't be selected, until something laid it out again (Replace Fonts
drew only the texts it changed). Fonts are also found by their full name ("Arial Bold"), as Windows finds them.

## Fill and spacing

A text object can have any fill a path has (Property inspector: the fill kind beside the colour box; a gradient, pattern
or dither shows as a swatch that opens its editor, and its handles show on the canvas). Gradient, pattern and web
dither fills shade the glyphs, sampled at each pixel's canvas coordinate as for paths; a texture applies over them.
Plain colour stays per character. While a font is missing and the text hasn't been edited, a fill change re-shades the
stored glyphs. **The Gradient tool's drag** (and the Paint Bucket's, with a gradient fill) puts its gradient on the
selected text wherever it starts, off the text too, as on a selected path (Fireworks MX; FireCraft only took paths until
2026-12-21). A Paint Bucket click on text gives its characters the colour, or the text the gradient, pattern or dither.

**Fill handles in the file**: Fireworks MX reads a text's gradient handles (`PCFb PSXf..PFYf`) only in its header, after
`ORIi` and before `MTXv XFMi` (gym2.png, saved by MX). FireCraft appended them to the end of new text's record until
2026-12-21, so MX read them as 0, 0 and drew the gradient's first colour only (the user's emoji_fc.png; checked with MX
under Wine: its handles read 0, 0, and after the fix the saved positions, its redraw showing the gradient). Checked on `gym2` (a linear gradient over mixed fonts, sizes, widths and spacing): MX redraws
FireCraft's saved file the same way (with the fonts installed; the reference image itself was drawn with a
replacement for Prototype).

Range kerning (`RKNf`) is an em fraction in Fireworks MX (`0.34`: letters 34% of the size apart); Fireworks CS
records count tenths of that. FireCraft keeps MX's unit and converts CS records when reading and writing.

**Baseline** (`BLSf`, pixels; Fireworks' Baseline Shift) raises the characters that have it, or lowers them when negative.
The line stays where it is, with the characters that aren't shifted, also when the whole text is shifted (Fireworks MX
and CS6, measured 2026-12-17, `probes/baseline_shift`). Until 0.5.2 the first line moved down by its largest shift, so
shifting a whole text did nothing and shifting part of a line up moved the rest down.

**Paragraph settings** (`PINf`, `PSBf`, `PSAf`; Property inspector and Text Editor since 0.5.2: Indent, Before, After):
the first line's indent and the space before and after the paragraph, in pixels. Fireworks MX and CS6 agree on them
(measured 2026-12-17, `probes/paragraph_spacing`): the space after is below its paragraph and is that of the paragraph's end
(its break), the space before is above it, both add up, and no space goes before the first paragraph. FireCraft took the
space after from the *next* paragraph until 0.5.2, which showed when they differed. Fireworks MX draws negative values as
0, CS6 draws them; the fields start at 0. Like the alignment, they change the whole paragraphs the caret or the selection
is in (`engine::text::format_paragraphs`).

**A character wider than its block** (a narrow block, or a large horizontal scale) gets a line of its own and sticks out:
to the right when aligned left or justified, to both sides centered, to the left aligned right; Stretch squeezes it to the
block's width. One that ends a paragraph is followed by an empty line. So Fireworks MX (measured 2026-12-17,
`probes/narrow_text`), and FireCraft's own text. Fireworks CS6 draws nothing at all of such a block, which FireCraft does
for text made in Fireworks CS only; until 0.5.2 it did for all text.

## Orientation

`ORIi`: 0 horizontal, 2 horizontal right to left, 3 vertical with columns left to right, 1 vertical with columns
right to left; set from the Property inspector's orientation menu. Measured with Fireworks MX's Convert to Paths
(Arial 24): vertical text stacks the characters upright, one column per line, each column one em wide and each
character one em tall less its pair kerning (MX kerns down the column too). A character sits at
`round(column left + (em - advance) / 2)`; the baselines start at `top + 0.8 em`; MX's whole pixels are C casts,
`(int)(v + 0.5)`. The alignment (Top, Centered Vertically, Bottom; the same `JSTi` values, also in Text > Align)
places a column in the block's height, unrounded. The block is the columns. Between two columns is what the second's
line spacing is more than its size, plus paragraph spacing (measured 2026-12-17 at 100, 120 and 150%, 50 px, with mixed
sizes: within 2 px; FireCraft used to set columns one em apart whatever the leading). Columns right to left keep the
block's right edge as they change. Right-to-left horizontal text mirrors each
line. FireCraft matches MX's positions exactly for top-aligned columns, within 1 px otherwise. Text turned
horizontal again grows with its text; the Text Editor shows it horizontally.

**Fireworks CS's vertical text** (CS6, measured 2026-12-17 with Arial and DejaVu Sans,
`probes/cs6_text_vertical_path`): upright characters one em apart too, the first baseline 0.88 em below the column's
top, columns a line spacing apart and always right to left (CS6 draws `ORIi` 3 as 1, and right-to-left horizontal text,
2, as ordinary text). Point text's anchor (`LFAf`, `TOAf`) is the middle of its first column, at the column's top, middle
or bottom by the alignment; in a block the first column's middle is the font's Latin ascent less 0.36 em from the right
edge, and columns wrap at the block's height. FireCraft lays such text out the same way, within 1 px (until 0.5.2 it turned
the characters on their side once the text was edited). Not matched: CS6's spacing around a change of size (45 px between
a 30 and a 48 px column at 120%; FireCraft up to 14 px off there).

## Text on a path

Fireworks MX keeps text on a path as one object: the text's record keeps its block (`LFT`..`BOT`, as typed) and gets
`TAPv { TAMi mode, CHOf offset, PTHv path }`, the whole path element (stroke and all). FireCraft reads, draws, edits and
writes it (layout from FirePixel's on-path model):

- Text > Attach to Path (Ctrl+Shift+Y): exactly one text object and one path selected; the path becomes part of the text.
- Text > Detach from Path: the path comes back below the text, whose block keeps its size, centred on the path's bounds.
- Orientation (Rotate Around Path, Vertical, Skew Vertical, Skew Horizontal: `TAMi` 0-3), Reverse Direction (the path's
  points reversed, as MX writes them), and the Property inspector's Text offset (`CHOf`).
- Editing: clicks on the characters place the caret along the path; the path is outlined while editing.

Checked with MX: an ellipse attached in FireCraft and saved, then redrawn by MX, is pixel-identical to MX's own Attach to
Path. FireCraft's drawing of MX's on-path text has the right geometry in all four orientations, with the offset and
reversed; the remaining drift along the line is MX's small-size character widths (see Convert to Paths). Fireworks CS
text in a path (`TFTi` 3) is still shown from its stored image only.

## Text in perspective

Text with a perspective transform (Distort, Skew's corners) is drawn from its characters' outlines through the matrix, as
Fireworks MX draws it: sharp however much it's enlarged (measured 2026-12-18, `probes/text_horizon`; FireCraft used to bend
the flat drawing, which blurred). A perspective has a *horizon*, a line where it runs off to infinity, and a strong warp can
put it across the text. Fireworks MX draws nonsense there (nothing on the canvas in the probe). FireCraft draws the side
the middle of the text is on, up to 2048 px from that middle (`PERSPECTIVE_REACH`): before, such a text (the user's
`textTest3_1_fc.png`) made a picture of 10463 x 9443 px at every step of a drag, 2.3 to 2.8 s in a debug build, now 0.08
to 0.14 s. While it's dragged with the transform tools it is drawn afresh at each step too. Bitmaps and symbols warp as
before, across the horizon too. `crates/engine/examples/text_time.rs` times a document's texts (STROKE, DISTORT).

## Text Editor

Text > Editor... (Ctrl+Shift+E, from Fireworks MX's shortcut file) opens MX's Text Editor on the selected text object:
font, size, colour, B/I/U, kerning, leading, alignment, scale, baseline, anti-alias and Auto Kern above a text area
that shows the text in its own fonts, sizes and colours, all of it selected. Show Font and Show Size & Color unticked
show it plainly (one font; one size in black) without changing the formatting. The area wraps at its width, scrolls,
and turns dark for light text. Typing, selection and formatting work as on the canvas (it edits a working copy with the
Text tool's code); OK and Apply put it back as one History step, Cancel and Esc leave the object as it was.

## Transformed text

Measured 2026-12-24 with the user's own Fireworks MX on Windows (`probes/text_hinting_mx`: 9 fonts, sizes, and anti-alias
modes, each scaled, stretched, turned, and in symbols). Text drawn as typed, or only moved, comes from the text engine:
hinted for its size, with its anti-alias mode. Once its matrix does more than move it, in an object as in a symbol
instance, Fireworks MX fills its letters as **paths** instead, the ones Convert to Paths makes:

- Each outline is hinted by the font at **1000 pixels per em**, whatever the text's size, then scaled to it: heights and
  stems are whole thousandths of the size (Arial's H at 30 px is 21.48 high, its design 21.474). It isn't hinted for the
  size or the result.
- Letters and baselines are on whole pixels **before** the matrix.
- They are filled like any path (4 x 4 samples), so Smooth, Crisp, and Strong look the same.
- "No Anti-Alias" (a fill with a hard edge, `FETi` 0) stays hard, as typed and transformed. FireCraft used to draw it
  smooth, and lost the setting when such a text was edited.

FireCraft does the same for Fireworks MX text, and its own. Arial 30 at 150% went from 794 pixels more than 16 levels off to 3 (of 1968),
turned by 30 degrees from 326 to 6; no cell of the sheet has more than 13. Fireworks CS text has
its own way (below). Fireworks MX under Wine draws transformed text nearly as Windows does (Arial 30 at 150% differs most,
103 pixels), but Wine's italic "m" comes out upright as typed.

**Strong** text as typed is Smooth's hinted letters drawn twice, the second time a quarter pixel (one sample) to the left
and down: 0 pixels off in Arial regular, bold, and italic from 9 to 30 px, but for one (`probes/text_underline_mx`, Windows).
FireCraft had a tone curve of its own for it: 331 pixels off in Arial 30.

Open: in Arial at 40 px one or two letters are a pixel off, and in Trebuchet MS at 16, 30, and 40 px (the letters' places,
see Convert to Paths).

### In Fireworks CS

Measured in CS6 under Wine 2026-12-24 (`probes/text_hinting_cs6`, Arial and Myriad Pro). Transformed text stays text: it
keeps Smooth, Crisp, or Strong, and its letters are hinted at the size they're **drawn** when they stand straight (scaled,
mirrored, turned by quarters), else not. FireCraft does so for Fireworks CS's texts. Quarter and half turns, and texts in
scaled symbols, come out the same in Smooth and at most 18 pixels off in Crisp. Pixels that differ elsewhere, by about half a
tone at most (Arial 12 and 30; Smooth also Arial Bold 20):

| | Smooth | Crisp |
|---|---|---|
| Scaled | 1 to 41% | 8 to 33% |
| Turned by 30 degrees | 15 to 21% | 27 to 48% |

Strong isn't Fireworks MX's: stems grow to the left and bars down, but not below the letter. FireCraft uses a tone curve
over unhinted letters, close but not exact: 225 of 1039 pixels differ in Arial 30, 86 of 156 in Arial 9.

Open: the underline's depth. CS6 varies it by font (0.17 to 0.3 of the size below the baseline), by none of the font's
own values found; FireCraft adds 0.1 to the font's.

**FireCraft's own text** is drawn by these rules when the document's Text setting is Modern and by Fireworks MX's when it
is Legacy (user's decision, 2026-12-24); its layout is Fireworks MX's in both (`FMLb`). That covers Strong, transformed and
stroked text, underlines, and Convert to Paths. The setting counts when a text is drawn (`Text::cs_drawing`, not saved:
it follows the document): changing it redraws the texts FireCraft drew, pasted texts take the new document's from their next
edit on, and Fireworks' stored pictures stay until edited. Checked against CS6 laying out a FireCraft file again
(`probes/text_modern_cs6`, underlined Arial 30, three modes, typed, at 150%, and turned): closer than by Fireworks MX's
rules in all nine cells, by a third to nearly two thirds of the difference. The rest is mostly CS6's letter spacing.

Don't measure Courier in CS6 under Wine: the prefix has no Courier fonts, so Wine's own `coure.fon`/`courier.ttf` stand
in, and it looks corrupted (reported by the user, 2026-12-24).

### Letters wider or narrower than their height

With a horizontal scale (or a stretched CS text), letters are hinted across at the size of their width and up and down
at the size of their height. Texts drawn by Fireworks MX on Windows come out nearly the same this way (`Buttons.png`: 94
pixels off before, 1 now; `tut2_final.png`: 112 and 4). Fireworks MX under Wine differs (133 of 701 pixels in Arial 30 at
70%), so it's no reference here.

## Convert to Paths

Checked against Fireworks MX (`convert_compare` example, MX's own conversion of the same file): each text object becomes
a group with one path per character in text order (none for spaces), then an underline path after each stretch of
underlined characters. The outlines are those of transformed text (below), through the text's matrix; MX's nodes and handles match to within 0.06 px (Arial, Trebuchet MS). Each path has the text's fill
(a gradient keeps its handles) or its character's colour, and no stroke; the group keeps the text's effects, opacity
and blending.

Underlines in Fireworks MX text go by the text's size alone, not the font's own underline: the top 0.144 of the size below
the baseline and 0.072 of it thick, each rounded to whole pixels, at least 1 px, one per stretch of one color, in that color
(measured 2026-12-24 on Windows in 8 faces, and under Wine, which draws them the same, at 97 sizes from 8 to 150). The
earlier rule, by the font's values, fitted Trebuchet MS 30. Fireworks CS records keep FirePixel's measured rule.

Character positions in Fireworks MX text (measured with MX's own Convert to Paths on Arial 8-36 px, 484 letter
pairs and whole lines): exact advances accumulate along the line and each character lands on the nearest whole pixel;
pair kerning comes from the `kern` table only (as Windows applies it, not GPOS) and is scaled by the font's cell height
(`usWinAscent + usWinDescent`, Arial 2288 units), not its em. FireCraft does this for MX text: 494 of 507 positions on
the test lines exact, the rest within 1 px; across the reference files the mean difference from MX's stored images fell
from 46% to 35%. Two results don't fit, and Fireworks MX on Windows shows them too (`kerning_check_win2.png`): no kerning for
" A" (while " T" is kerned) and a 2 px kerning for "St", which Arial doesn't define. FireCraft doesn't reproduce them yet. Fireworks CS
records keep FirePixel's per-character rounding.

### Bold and italic faces

Bold and italic text uses the family's own bold or italic face when it is installed, as Windows
picks it for Fireworks MX: Arial bold is Arial Bold's outlines and advances (`arialbd.ttf`).
Only a family without such a face is emboldened or slanted. Before 2026-12-06 FireCraft always
emboldened the regular face (its text layout, from FirePixel's, resolved every run as regular),
so bold text was lighter than Fireworks MX's wherever a real bold face exists, Windows
included: `helloText.png`'s "Hello" (Arial Bold 96) fell from 30% to 1.9% different from Fireworks
MX's stored image, its squashed "helloworld" from 63% to 2.0%, and the reference files' text
from 30.3% to 26.1% on average (`crates/engine/examples/text_compare.rs` with the fonts folder;
the few objects that got worse use fonts not installed here, Georgia, or small sizes). Fireworks
MX's synthetic bold (a font without a bold file) keeps the outlines' curves and is narrower than
FireCraft's (roadmap).

### Auto Kern

Measured on 2026-12-06 with Fireworks MX on Windows (`helloText2.png`: "lo" in Arial and Arial
Bold 96, Auto Kern on and off; `autokern_probe.png`: `kern2.png` from `text_handles_doc.rs`,
"Hello wave Typography LT AV To" in Arial and Arial Bold at 12, 24, 48 and 96 px, each with Auto
Kern on and off, opened and saved by the user so Fireworks MX drew every line) and under Wine:

* **Auto Kern on**: the exact advances, with the `kern` table's pairs (above), and **each
  character at its fractional position**, anti-aliased there: the "o" of "lo" in Arial 96 sits
  21.33 px after the "l". Whole-pixel positions were 1.7 to 2.7% off those four objects; fractional
  ones match them exactly, and "Hello" in `helloText.png` too. Across the reference files the
  text's mean difference fell from 25.4% to 22.8% (UIQ.png 18.8% to 0.3%). Fireworks MX under Wine
  puts the characters on whole pixels.
* **Auto Kern off**: each character's advance rounded to whole pixels on its own and the
  advances added up (no pairs). Exact at 24 and 48 px, regular and bold; at 96 px Fireworks MX
  rounds Arial's 53.39 px "e" and "o" up to 54 (not its hinted width, which is 53, nor what the
  font's device metrics or cell-height widths give at 24 px), so long lines drift up to a few
  pixels; 12 px lines differ too. Not matched yet.
* Toggling Auto Kern therefore moves characters by those fractions even without kerning pairs
  ("l" and "o" in "lo"), which is what the user saw in Fireworks MX.
* Fireworks MX doesn't kern " A", and kerns "St" instead ([Kerning in Fireworks
  CS6](#kerning-in-fireworks-cs6), with Windows' figures); FireCraft does the same.

### Kerning in Fireworks CS6

Fireworks CS6 kerns differently from Fireworks MX (measured 2026-12-06 under Wine, both on the
same file: `pairs_liberation.png` from `text_handles_doc.rs`, 16 pairs each between two "l"s in
Liberation Sans, Arial's metrics, at 24, 48 and 96 px, Auto Kern on and off; CS6 asked to update
the legacy text, Update chosen). The kerning each applied (on minus off, in pixels at 24 / 48 /
96 px):

| Pair | Fireworks MX | Fireworks CS6 |
|---|---|---|
| " A" (in the `kern` table, -113 units) | 0 / 0 / 0 | -2 / -2 / -6 |
| "St" (in no table) | -1 / -2 / -4 | 0 / 0 / 0 |
| "AV" (-152 units) | -2 / -3 / -6 | -2 / -4 / -7 |
| "Te", "To", "Ta" (-227 units) | -2 / -5 / -11 | -3 / -5 / -11 |
| "F," (-227 units) | -3 / -4 / -10 | -3 / -5 / -11 |

* Fireworks MX leaves out " A" and kerns "St" by about what " A" would get (1.2 / 2.4 / 4.7 px
  at its cell-height scale), as if a lookup confused the two (they are 0x33 apart in both
  characters: 0x20 to 0x53, 0x41 to 0x74). Fireworks CS6 kerns " A" and not "St", as the font says.
* Fireworks CS6's kerning is often a pixel stronger: scaled by the em, not by the cell height as
  Fireworks MX's is.

FireCraft lays out Fireworks CS text (`cs_layout`, from CS files) with the em-scaled pairs (GPOS,
then the `kern` table), as FirePixel does, which agrees with these; MX text and new text follow
Fireworks MX.

**Fireworks MX on Windows** (`kernpairs_probe.png`, the same pairs in Arial, rendered by the
user): every pair is where FireCraft's model puts it (fractional, the `kern` table's pairs scaled
by the cell height) to within 0.15 px, except the two above, the same as under Wine: " A" not
kerned, and "St" kerned by exactly -1.00, -2.00 and -4.00 px, " A"'s 1.18, 2.37 and 4.74 px cut to
whole pixels (so from another, integer source). FireCraft does both for Fireworks MX text
(`mx_pair_kerning`): the probe's lines now match to 0.0 or 0.1% apart from the Auto Kern off
lines at 96 px that hold a 53.39 px character (the rounding below), and the Auto Kern on lines of
`autokern_probe.png` fell from 7 to 15% to 0.1 to 1.3%. Whether other fonts and pairs are confused
the same way is untested.

## Stroke

A text object's stroke is stored as a path's (`PATv`'s `BPLv` brush, `BRPi` placement, textures) and edited with the
same Property inspector controls. Fireworks MX draws stroked text exactly as its Convert to Paths result (checked: MX's
stroked text and its own converted paths differ by 5 pixels): every character filled from its outline and stroked in
turn. FireCraft does the same, so stroked text matches MX in all placements and sizes tried (1-6 px inside, centred,
outside; Arial 36, Prototype 30), and MX redraws FireCraft's saved strokes identically. The characters count as text
outlines (`PTTi` 1): like MX, a centred stroke of 1 px or less on them is drawn inside, which keeps it crisp. Convert
to Paths keeps the stroke on each character, marked the same way.

### Fill over stroke

"Draw fill over stroke" (`FOTb`) puts the fill on top. For a path, the fill (with its texture) is laid over its
stroke. For text, Fireworks MX strokes every character first and then fills every character over all the strokes, so
a wide stroke can't cover the next letters (checked on `gym3`: a 13 px 3D Glow stroke behind a gradient-filled
Arial 18 line). Without it, each character is filled and stroked in turn, as before.

The checkbox is in the stroke options (Property inspector and the Stroke Options window). Fireworks MX shows it for
every path, lines and unfilled shapes included; FireCraft shows it only when the selection has a fill (text always
does), since otherwise it changes nothing. A path keeps its setting while it has no fill.

## Text menu

Read from Fireworks MX's menu resource and shortcut file, and checked in MX: Font, Size (Other..., Smaller and Larger
change by 1 pt, presets 8-120), Style and Align are always enabled and change the text being edited, the selected text
objects, or the Text tool's settings, with the current values checked. Shortcuts: Plain/Bold/Italic/Underline
Ctrl+Alt+Shift+P/B/I/U (also F5/F6/F7 for the first three), Align Left/Centered/Right/Justified/Stretched
Ctrl+Alt+Shift+L/C/R/J/S; they work while editing too. Editor... and Convert to Paths need text selected, Attach to Path
text and a path (Ctrl+Shift+Y), Convert to Paths is Ctrl+Shift+P, Check Spelling Shift+F7. The vertical Align items,
Orientation and Reverse Direction are for vertical text and text on a path.

## Commands > Text

**UPPERCASE**, **lowercase** and **Title Case**, Fireworks CS6's Commands > Text > Case Uppercase, Case Lowercase and
Case Uppercase First (JavaScript commands in its `Configuration/Commands/Text`; Fireworks MX has none). They change the
characters themselves, each run keeping its formatting, as one History step: the selected text objects whole, and,
unlike CS6's, the text inside selected groups (where labels often are); while text is edited, its selected characters
(all of it with only a caret). Title Case capitalizes each word's first letter and lowercases the rest ("hELLO" and
"HELLO" become "Hello"); CS6's leaves the rest as it is ("hELLO" to "HELLO"), which the user counts a bug (2026-12-15),
so FireCraft doesn't copy it.

**Use Language for Text Case** (on by default; a preference) applies the interface language's rules through ICU4X's
`icu_casemap`, the same on the desktop and the web: Turkish and Azerbaijani "i"/"İ" and "ı"/"I", Lithuanian dots, Greek
capitals without accents, Dutch "IJ" at a word's start, and Title Case past punctuation before a word ("«merhaba" to
"«Merhaba"). Off, the commands do exactly what CS6's do: Unicode's default mapping, as JavaScript's `toUpperCase` and
`toLowerCase` ("seti" to "SETI"), and Title Case on the character after white space, punctuation included (the rest
still lowercased). In every language but Lithuanian (and Turkish and Azerbaijani, whose rules give it anyway) "İ"
lowercases to a plain "i": Unicode's default (and CS6's JavaScript) gives "i" plus a combining dot above (U+0307),
which a font without the mark draws as a box after the "i" (seen with English, 2026-12-15). Either way "ß" becomes "SS" (`engine::text::change_case`, tests beside it).

## Font list

While the font list is open, typing finds a font by name, as in Fireworks: a letter goes to the next font starting with
it (pressing it again steps on), and letters typed within a second narrow the search. Arrows, Page Up/Down, Home, End and
Enter work too. The list opens at the current font.

The list leaves out macOS's own hidden fonts, whose names start with a dot (".SF NS Mono", ".Aqua Kana": about 80 of a
Mac's families), as Mac programs do, whether they come from the system, a Fonts folder or the browser; so does Missing
Fonts' list of replacements. Text that names one still draws with it, and FIRECRAFT_REPORT still logs them.

A second list beside it, **Style**, lists the family's styles (Fireworks CS's second font list): Thin to Black for
Akrobat, Regular, Italic, Bold, Bold Italic and Black for Arial, lightest first. It shows the selection's style, blank
when the selection has several; picking a family keeps the style where the new family has it.

## Font names in the file

Measured 2026-12-14 with Open Sans (Extrabold and Light are Windows families of their own, as Akrobat's weights are)
and DejaVu Sans, `crates/engine/examples/text_names_doc.rs`; probes in `~/Documents/work/probes/text_fonts`.

* **Fireworks MX finds fonts through Windows' families** (`name` ID 1) plus `BOLb`/`ITLb`: "Open Sans Extrabold"
  draws Extrabold, bold "Arial" Arial Bold. Any other name is a missing font (the Missing Fonts dialog on opening, a
  blank font box): measured on Windows with `crates/engine/examples/font_name_probe.rs` (probe and Windows re-save in
  `~/Documents/work/probes/text_fonts`): a PostScript name (`Arial-BoldMT`) draws a replacement font even once
  edited; a full name ("Arial Bold") draws regular until the text is edited, then the right face.
* **Fireworks CS** writes its runs' PostScript names (`TFSv/FONs`), the first run's family in the record's own `FONs`
  and its PostScript name in `CFTs`, and starts `TFSv` with every run attribute (`FONs` .. `PSAf`, `FCLi` before `PINf`;
  Fireworks MX writes the text alone). Without that start, Fireworks CS draws the text but can't hand it to its scripts
  (`textRuns` fails with -2147221503, so JavaScript commands can't touch it). Its text engine (Property inspector,
  scripts, editing) knows fonts by PostScript name or by family name for the regular face only: with Windows' names in
  the runs ("Open Sans Extrabold", "Arial Black") its Property inspector shows no font and a re-layout falls back to
  Myriad Pro, though its renderer alone found them. It draws `BOLb` as bold added to whatever face it found, even a
  bold one (bold "DejaVu Sans" 208 px wide where `DejaVuSans-Bold` is 198), and doesn't find full names ("Arial Bold").
  Its legacy-text Update is worse still: bold "DejaVu Sans" became DejaVu Sans Book.
* So FireCraft keeps each run's face (a Fireworks CS file's "Akrobat-Black" is no longer cut down to "Akrobat", which
  drew Regular after an edit) and saves it by the document's Text setting ([below](#the-text-setting)). Set to
  Modern (`FontDb::fireworks_name`): a family's regular face by the family's name ("Arial", "Akrobat"), which
  both programs find, any other face by its PostScript name (`Akrobat-Black`, `Arial-BoldMT`), with bold and italic
  only where added to it, the record's `FONs`/`CFTs` and the start of `TFSv` as Fireworks CS writes them. Such a face is a
  missing font in Fireworks MX (shown as stored until edited). Set to Legacy: Windows' names and flags throughout,
  as Fireworks MX writes them. Fireworks CS's own texts keep PostScript names in either.
* **B and I** follow the setting too, whatever the file named the font: set to Legacy they are on for a family's
  bold or italic member (Arial Italic: Arial with I on, as in Fireworks MX); set to Modern they are Fireworks CS's:
  bold or slant made up on top of the style chosen in the Style list, which stays as it is (Arial Italic: the style
  Italic, I off; B on Arial Regular leaves it Regular). Clicking them follows the same rule (`engine::text::set_bold`).
  The two are independent in CS6, so Arial Bold with B on is bolder still, and I slants an italic further (measured
  2026-12-17 with eight faces, `probes/cs6_faux_bold`; until 0.5.2 B in Modern picked the family's Bold and went off
  again). Runs keep them apart as `faux_bold`/`faux_italic` beside `bold`/`italic`; a record with Fireworks CS's block
  has the first as `BOLb`/`ITLb`, Fireworks MX's the second. Switching a document to Legacy turns made-up bold into
  the family's Bold. CS6's made-up bold is thin: each side of a stroke moves out by a 300th of the size, up to the next
  quarter pixel (0.25 px to 60 px, 0.5 at 100, 0.75 at 200), which FireCraft matches (widths the same, ink within
  4%); bold a family lacks in Legacy mode keeps the heavier drawing from FirePixel. Measured 2026-12-14: Fireworks CS6 re-laying out FireCraft's texts reports and
  draws the right faces; their boxes grow a few pixels (CS's line is the font's ascent and descent, Fireworks MX's
  the em), the glyphs stay within 2 to 3 px.
* A family whose name is also its regular face's PostScript name ("DejaVu Sans", `DejaVuSans`) with Bold on means the
  family's bold face, as Windows finds it; FireCraft drew the regular face emboldened before (191 px wide for 206).

### The Text setting

Neither way suits both programs for a four-style family's bold or italic, so each document has a **Text** setting (the
document's Property inspector; Preferences > Fireworks compatibility for new documents), like Color math and
Perspective symbols. The choices are named for the user, not the program version (user's wording, 2026-12-15):
**Modern** (new documents, Fireworks CS's files, FireCraft's files saved so: root `FCTi` 1) saves text as Fireworks
CS4 and later write it, as described above and below; **Legacy** (files from Fireworks MX and other versions before
CS4, and FireCraft's saved before the setting existed) saves text exactly as Fireworks MX writes it: Windows' names and
`BOLb`/`ITLb` for every face, no `CFTs`, no Fireworks CS block, so Fireworks MX finds every font (checked:
bold DejaVu Sans opens with no Missing Fonts dialog and draws as FireCraft) and Fireworks CS asks to update the text, as
for any Fireworks MX file. The tooltip says which to choose: Modern for Fireworks CS4 and later and FireCraft, Legacy for
files still opened in older versions. FireCraft's own texts (`FMLb`) are written in full at every save, so a change of
the setting reaches texts that weren't edited. The setting also decides whose
rules draw FireCraft's texts ("In Fireworks CS" above). In code the setting is `Document::mx_text` (Legacy = `true`).

## Fireworks CS's legacy text

Fireworks CS (CS4 on) lays text out with a different engine. Its text reader (CS6 `Fireworks.exe`, read 2026-12-14)
marks a text **legacy** unless its record has any of `LFAf`, `TOAf`, `RIAf`, `BOAf`; on opening, any legacy text with
no fonts missing brings up the dialog in `<language>/Resources/Fireworks Resources.dll`, DIALOG 19177 ("This file contains
text that was created in a previous version of Fireworks...": OK, Update, Cancel); with fonts missing too it is
DIALOG 19178, the Replace Fonts dialog with the same sentence added. OK keeps legacy texts drawn from their stored image
until edited (as missing fonts do); Update lays them out again in CS's engine from the old record (Akrobat Black, stored
as "Akrobat", came out Regular). Every Fireworks MX file with text and its fonts installed shows the dialog. (String
12273, "Due to significant improvements done to our text engine...", has no reference in CS6's code: a CS4 leftover.)

FireCraft therefore writes its own texts with Fireworks CS's block as well (when the document's Text is Modern),
keeping Fireworks MX's layout: a click-made text (growing with its typing) as CS point text, `TFTi` 0, `LFAf`/`TOAf` its
alignment point (left, centre or right edge) on the first baseline, `RIAf`/`BOAf` 0 and `ATEb` 1 (without it Fireworks
CS wraps the text at its width and cuts off the lines below); a dragged block as CS's box, `TFTi` 1, `LFAf`..`BOAf` the
block; and `FMLb` 1, FireCraft's mark that the layout is Fireworks MX's (`cs_text` in `crates/io/src/read.rs`), which
Fireworks MX and CS ignore and drop on re-saving (tested; Fireworks MX drops CS's block too). A rotated or scaled text
keeps its `MTX`, as Fireworks CS writes its own. Since 2026-12-17 vertical, right-to-left and on-path texts have the
block as well, as CS6 writes them: vertical text as above (`TFTi` 0 or 1), text on a path `TFTi` 2 with its typed block
in `LFAf`..`BOAf` and where the text came out in `LFTf`..`BOTf`, which CS6 clips to when it lays the text out (with the
typed block there it drew nothing). CS6's own layout of them, against FireCraft's: vertical text the same rows, columns
within 4 px (left-to-right columns come out right to left); text on a path within 3 px in all four orientations.
Fireworks MX draws text on a path the same with or without these fields.

**Where Fireworks CS puts the text.** Laying FireCraft's text out itself (an edit, or no stored image), Fireworks CS6
places it from `TOPf` (moving `TOAf` by 10 px moved nothing, moving `TOPf` did, `BOTf` didn't; measured 2026-12-14 with
`crates/engine/examples/anchor_probe.rs`, Arial, DejaVu Sans and Open Sans at 48 and 96 px, leading 100 to 150%): point
text's first baseline 0.88 em below it (font-independent; Adobe's em box), a box's the font's Latin ascent below (the
height of "d": 0.716 em in Arial, 0.76 in DejaVu Sans and Open Sans), with `TOPf` cut to a whole pixel. Fireworks MX
puts it 0.8 em below. Written unchanged, the text moved in Fireworks CS: point text 0.08 em down, Arial boxes 0.084 em
up (2 px at 24 px). So FireCraft writes `TOPf`/`BOTf` (and a box's `TOAf`/`BOAf`) moved, to a whole pixel, so CS's first
baseline falls on FireCraft's (vertical text, blocks too, by the 0.08 em of point text), and keeps the amount in `FMYf` to read its own block back. Checked with
`crates/engine/examples/baseline_probe.rs` (one and two lines, leading 100 and 120%): every text's ink at the same rows
in Fireworks CS6's re-layout as in FireCraft, widths within a pixel. Fireworks MX, which lays text out from `TOPf` too,
then draws such text up to that amount off (2 px at 24 px); with Text set to Legacy nothing is moved.

Fireworks CS's `LFT`..`BOT` is where its text came out, which can be well below its box (`BOAf`): a 100 px box holding
two 110 pt lines ends 231 px down. When Fireworks CS lays a text out itself (no stored image, or once edited) it
**clips it to `LFT`..`BOT`**. FireCraft wrote the box there for every Fireworks CS text until 2026-12-14, so such a
text, without its stored image, came out cut off after its first line, or blank (GitHub issue #2's missing labels may
be this; unconfirmed). An unchanged Fireworks CS text now keeps CS's `LFT`..`BOT`, moved with it; an edited one gets
FireCraft's layout's (Fireworks CS6 then lays the poster probe out identically to its own, 0 px apart).

## Missing fonts

Opening a document whose fonts aren't here offers Fireworks MX's choice: **Maintain Appearance** keeps the stored
images, and text you edit afterwards uses a replacement font; **Replace Fonts** swaps them now and redraws.

FireCraft goes further than Fireworks MX in two ways: changing only the colour of text whose font is missing
recolours its stored glyphs instead of redrawing them in a replacement font, and a **Fonts folder** in Preferences
adds a folder of `.ttf`/`.otf` files, such as fonts recovered from backups. The file keeps the original font name, so
text picks the real font up again once it is available. In the browser, **Use Installed Fonts...** (at the top of
the font lists while the computer's fonts aren't there, in Preferences and Missing Fonts) asks for permission to use the computer's fonts, in browsers that offer it (Chrome and Edge). Names
are listed at once and each font's data is fetched when something needs it; the permission lasts between visits. The
Fonts folder works everywhere, and can be the computer's own: in browsers that can't hand the fonts over (Firefox,
Safari), Use Installed Fonts... shows its path (`/System/Library/Fonts`, `/usr/share/fonts`) and how to choose it. On
Windows the folder is **dropped on the page or pasted** instead, from File Explorer (`C:\Windows`): no browser's folder or
file window opens Windows' Fonts folder ("not valid", "You don't have permission"). Any folder with fonts can be dropped
or pasted, at any time. Measured by the user on Windows 11, 2026-12-19: the folder itself gives Firefox 162 all 340
fonts; its 430 files selected instead crash Firefox when dropped, and only one arrives when pasted. Only the fonts' names are read then, subfolders included; a font is read when text needs it, and the
browser keeps a copy of the files for later visits (tried with the 339 fonts, 356 MB, of a Windows 11 PC, 2026-12-19);
a copy cut short by closing the page isn't used. On Linux the folder window's own button chooses the folder: Enter after
typing the path cancels it (GTK's, in Chromium, 2026-12-19). The macOS steps work in Safari (the user, 2026-12-22).
Choosing, dropping or pasting the Fonts folder **imports** it, once: the dialog stays open with **Loading fonts: 120
of 367** while the fonts' names are read, then **Keeping fonts in this browser: 120 of 367** while the files are copied
into the browser (IndexedDB), with a progress bar and **Cancel**; the fonts are offered when both are done. A dropped
or pasted folder opens the dialog. Cancel offers the fonts kept by then. A later visit takes the names from the kept
copy (they're kept with it) instead of reading every file again; a copy kept by 0.5.3 or before is read once more and
then gains them. If an import didn't finish (Cancel, or the page closed), the next visit offers the files kept and says
how many of the folder's are missing (choose it again in Preferences). If the browser won't keep the fonts, or can't
read the kept ones back, a message gives its error (the fonts chosen still work until the page closes). No "leave this
page?" prompt: the web version has none, unsaved documents included (the user, 2026-12-22). While the kept copy or the
browser's installed fonts are read, the font lists, Missing Fonts and Preferences show **Loading fonts...** with a
spinner instead of Use Installed Fonts....

The files are kept in batches (16 files or 64 MB to a transaction): one transaction a file took Safari minutes for a
Mac's 826 MB inside FireCraft, where its IndexedDB keeps 132 MB/s on an idle page (the user, Safari 17.6, 2026-12-22,
`tools/web-font-timing.html`). The import dialog has no spinner, which would redraw every frame. A worker doing the
reading and keeping (2026-12-22) was dropped the same day: Safari slowed its storage as much as the page's when the
page was busy, and the import's keeping failed there unseen. Each font file's first 256 KB are read at once, 64 files
at a time (0.3 s for a Mac's 367 in Safari, against 1.8 s for separate small reads).
Browsers' file and folder windows are opened from a file input kept on the page until it answers: Safari loses the
choice of one that isn't on the page when garbage is collected meanwhile, which made the first File > Open or Fonts
folder after a reload do nothing (reproduced in WebKitGTK 2.52, 2026-12-22).
Chrome and Edge on Windows name families as DirectWrite does, without weight and width words ("Gill Sans" for Gill Sans
Ultra Bold, "Franklin Gothic" for Franklin Gothic Medium). No font file has those names, so the fonts of a family without a
plain font are read for their own names, which are listed instead (2026-12-19).
When a text drawn here has Japanese, Korean or Chinese that no font has, the web version offers **Noto Sans JP, KR or SC**
from its own site (6, 5 and 11 MB, SIL Open Font License; `fetch_fonts.py` gets one exact version for the build), only the
ones the document needs (`borrow::cjk_needed`: shared characters go with the kana or Hangul in the text, else they are
Japanese if Japanese uses them all). Once downloaded they are kept in the browser and listed with the other fonts, loaded
when text needs them. The text keeps its own font, as always when characters are borrowed. Kept fonts are in IndexedDB,
and FireCraft unpacks the files itself, so browsers back to Safari 13 can do both.
A font that isn't there is replaced with Arial, Liberation Sans, Helvetica or DejaVu Sans, else Ubuntu. FireCraft's interface font, Ubuntu (Regular, Ubuntu Font Licence), is always offered for text too, like the built-in textures, after the other fonts and only when no Ubuntu is installed (an installed one, with its other styles, wins; `FontDb::register_bundled`). Until 2026-12-15 it was offered only while there was no other font (the browser before installed fonts were allowed), so it disappeared once there were.

## Characters the font lacks

Japanese typed in Arial, which has none, is drawn with another font's characters (`FontDb::borrow`,
`crates/text/src/font/borrow.rs`). The text stays Arial, in the Property inspector and in the file.

**Fireworks MX** does the same through Windows (fallbackFonts.png, saved by MX on the user's Windows PC, 2026-12-18:
three Arial 40 texts, "日本語", "Fire 日本語 text" and "レイヤー 한국어"). The file has one Arial run with the characters
in it and no other font's name. The characters are on the same baseline, and the lines stay where Arial puts them.

Measured on fallback_probe.png (probes/text_fallback/fallback_probe.jsf run in MX on the user's Windows 11 PC,
2026-12-18: 14 sizes of Arial, 10 other fonts, bold), with that PC's own fonts (`FP_FONT_DIRS`) and the example
`text_fit_mx`. The fonts are **MS UI Gothic** for Japanese, **SimSun** for simplified Chinese and **Malgun Gothic** for
Korean; many glyphs match to 0.0-0.1% of their ink. They are scaled (`borrow::windows_scale`), widths exact to 0.001 em:

* MS UI Gothic and SimSun by the text font's line (`usWinAscent` + `usWinDescent`) over Microsoft Sans Serif's (1.132
  em), the font Windows links them to: 0.987 in Arial, 0.978 in Times New Roman, 1.079 in Calibri, 1.232 in Comic Sans MS.
* Malgun Gothic so that it fits the text font's line above and below the baseline, never enlarged: 0.832 in Arial,
  0.871 in Verdana, 0.765 in Courier New.
* Tahoma (Japanese and Chinese) and Segoe UI (Japanese and Korean), which Windows links to these fonts itself: 1.
* Bold made up for a borrowed font widens it by only 0.001 em a character (FireCraft: 0).

Open: MX draws the glyphs up to 1-2 quarter pixels smaller than the scale says (39 px, not 39.5, in Arial 40), close to
what the fonts' `VDMX` tables give at four times the size, but not exactly; Segoe UI's Chinese (1.05, probably another
font); Korean in Tahoma and Verdana, whose glyphs didn't fit.

Under Wine, MX draws boxes instead, also with the Windows fonts installed there (all but Tahoma, 2026-12-18), so the
oracle can't show this. In MX any transform (scale, skew, distort) turns the
borrowed characters into boxes (the user, 2026-12-18); **FireCraft keeps them**, in Convert to Paths too.

* Only characters the text's font lacks are borrowed, so text that drew right is unchanged. Not borrowed: ASCII,
  spaces, controls and joiners, combining accents, private-use characters.
* On the desktop **the operating system names the font** (DirectWrite, Core Text or fontconfig, through
  `egui_system_font_provider`; apps/firecraft/src/system_fonts.rs), whatever the script. Tried before it, where they
  are installed (Windows): MS UI Gothic, SimSun and Malgun Gothic, to look as in Fireworks MX. Only these are scaled;
  other fonts keep the text's size.
* One font draws all of a text's borrowed characters of a script when it has them, so simplified Chinese doesn't mix a
  Japanese and a Chinese font; Han characters go with the kana or Hangul beside them. Failing that, each character gets
  its own. With none, the font's box shows as before.
* Bold and italic use the other font's own face when it has one, else they are made up, as for any font.
* Line heights, the text's frame and underlines go by the text's own font (`PositionedGlyph::line_font`).
* Arabic and Indic letters are borrowed one by one, without joining.
* A browser can't be asked: it draws missing characters itself, but only as pictures, and text needs outlines. With
  **Use Installed Fonts...** allowed (or the Fonts folder) there are only the fonts' names, not what they contain, so FireCraft looks for the usual
  fonts of each system by name (the lists in `borrow.rs`, also used by tools without a window) and fetches the first one
  that is there when text needs it (`engine::text::wanted_lenders`). A chosen Fonts folder works too.

* Variable fonts whose own default is lighter than Regular are drawn, and named, Regular (`sfnt::regular_weight`), in the
  interface too: Noto Sans JP's default is Thin (100), and some Linux systems ship such fonts for Japanese.
* Every font of a collection file is read: a browser hands over MS UI Gothic as the whole `msgothic.ttc`, whose first
  font is MS Gothic.

What has been tried (2026-12-18): Windows 11, by the user; Linux, with Noto Sans CJK installed (Japanese and Korean, the
interface in Japanese) and with a variable Noto Sans JP; the browser's choice of font from the real Windows files, not
yet in a browser. macOS only compiles: no Mac here.

**The interface** (menus, layer and file names) needs no list anywhere: on the desktop egui asks the same provider, a
font being read when a character first needs it, and in the browser it has the browser draw the character (no permission
needed).

## Emoji

A FireCraft addition (Fireworks MX, through Windows' GDI, draws no color emoji and no joined sequences). Reported by
the user 2026-12-21: 👩🏿‍🦰 from Windows' emoji panel (Win+.) in Arial came out as separate symbols, and ❤️ with a box
after it. Decided with the user the same day: full color, emoji keep their own colors, editing by whole clusters.

* **Clusters** (`crates/text/src/clusters.rs`, Unicode grapheme clusters): an emoji with its skin tone, joined emoji
  (U+200D), ❤ with its emoji variation selector (U+FE0F), keycaps, flags, a letter with its combining accents.
* **An emoji cluster** (shown as an emoji by default, or made one by what follows it; ❤ alone, ©, and ❤︎ with the text
  selector stay text) gets one font for all of it (`FontDb::emoji_font`): the run's own font if it's a color font with
  all of it, else the first of Segoe UI Emoji, Apple Color Emoji, Noto Color Emoji and other emoji fonts that has it all,
  else the system's choice for the whole cluster. It's shaped as one (rustybuzz), even with the usual one-glyph-a-character
  layout, so the font's ligature makes a sequence one picture. Other text keeps Fireworks MX's widths. Segoe UI Emoji
  has no flags: they show as two letters, as on Windows.
* **Joiners and variation selectors** a font lacks go with the character before them, and are nothing where that font
  lacks them too: never a box, never any width.
* **Color** (`crates/text/src/color.rs`): COLR layers and gradients, versions 0 and 1 (Windows 11's Segoe UI Emoji is
  version 1: linear, radial and sweep gradients, clips, every composite mode), and CBDT or sbix pictures (Linux's Noto Color
  Emoji, Apple Color Emoji). Painted over the letters, not part of their coverage (`render::render_parts`): the text's
  fill (gradient, pattern, dither) colors only the letters; layers that ask for the text's color get its run color.
* **Stroke** (`emoji_outline` in `crates/engine/src/text.rs`): the text's stroke goes around each emoji's outline. For
  a color (COLR) emoji that's the union of its layers' shapes (those with any color to show) in the font's own curves
  (`firecraft_doc::pathops`, adapted from FirePixel): Segoe UI Emoji's woman with red hair 43 nodes, the heart 28, the
  smiley 16. Uniting them takes about a third of a second for the woman (2,072 segments), once per emoji and size; the
  outline is kept. A picture emoji has no shapes: its edge is traced where the painted emoji is at least half opaque
  (`color::silhouette`; painted 192 px or more across, simplified to a tenth of a pixel; 120 to 145 straight nodes for
  Noto's). The emoji is the fill there: with Fill over Stroke it covers the stroke (an inside stroke hides, a
  centred one shows its outer half), without it the stroke goes over its edge, as on the letters. Convert to Paths keeps
  that order: the stroked outline under the emoji's shapes and pictures, or over them. Until 2026-12-21 the stroke went
  around Segoe UI Emoji's black and white glyphs (their own inner details, a little larger than the colored ones),
  always under the emoji, and picture emoji had none; the user expected the stroke over the emoji with Fill over Stroke
  off.
* **Convert to Paths**: a color emoji's layers become paths, bottom first, each clipped shape filled with its color, a
  linear gradient (`fc_Linear`) or a one-centred radial one (`fc_Elliptical`); sweeps, two-centred and repeating
  gradients become their average color. Picture emoji become one bitmap over the paths.
* **Text in perspective**: emoji, both kinds, are drawn flat in their own colors (up to 4 times larger where the
  perspective enlarges them) and that picture warped through the perspective, so their colors follow it. Until
  2026-12-21 color emoji went through as paths, whose gradient handles stayed flat (the woman's eyebrows and face
  shading didn't follow, the user), and picture emoji were left out.
* **Editing** (`text_tool.rs`): a click, the arrow keys, Backspace and Delete never stop inside a cluster.
* **The browser** asks for an emoji font (the families above first) when no loaded emoji font has an emoji, even if a
  black and white font has its characters.

What has been tried (2026-12-21): the Windows 11 fonts on Linux (`FP_FONT_DIRS`), with Segoe UI Emoji; Linux's Noto
Color Emoji; Convert to Paths compared with the drawn text (1.6% RMS, gradients the paths can't hold flatter). Not yet:
the emoji panel on a real Windows PC, macOS.

## Using the tool

A click starts a block that grows with its text; a drag sets a width to wrap to. Clicking text edits it; double-clicking
it with the Pointer edits it with all of it selected. Double-clicking text with the Subselection tool edits it with the
caret where it was clicked, nothing selected, text inside a group included: the way to edit a grouped label, since the
Pointer's double-click on a group only selects it (measured in Fireworks MX and CS6, 2026-12-15, GitHub issue #2). The
Text tool's click edits text inside a group as well, caret where it was clicked; a click anywhere else, a group's other
members included, starts new text at the top, outside the group (Fireworks MX, measured the same day).

Text is picked on its laid-out lines, from the first character to the last and from the tallest letter's top to the
deepest one's bottom, so the space between words and the inside of an "o" count, but not the empty rest of its block
(Fireworks MX: a double-click in the space of "In a group" edited it; a click right of "Top level", inside its block,
selected nothing). Inside groups too; masked text keeps the pixel test, since its mask can hide part of a line. Escape, clicking elsewhere or changing tools finishes, as one
History step; text left empty is removed. With characters selected the Property inspector formats them; with only a
caret, its changes apply to what you type next.

A block's height follows its text (measured: `BOT` = top + size x leading x lines). `ATEb` 1 marks a growing block (its
script call is `dom.setTextAutoExpand`; 0 for one drawn to a width; found 2026-12-18 on fallbackFonts.png, and MX files
have both). Until then FireCraft read text typed in Fireworks MX as a block of fixed width, which wrapped when an edit
made it wider, and saved it with 0. A growing block is 2 px wider than its characters, not rounded (all 75 texts of
fallback_probe.png, and welcomeBevel.png, inTransit.png, UIQ.png). It still writes its own `FAWi` 1 too, for older FireCraft versions.

## Resizing a text block

Measured in Fireworks MX on 2026-12-06 with `crates/engine/examples/text_handles_doc.rs` (a
growing block "Grow with me" at 40,40, a 200-wide block that wraps, and vertical text), dragging
with the Pointer and reading each result's block (`LFT`, `TOP`, `RIT`, `BOT`) from Fireworks MX's
save:

* A selected text block has **six handles**: its four corners and the middle of its left and
  right sides (of its top and bottom for vertical text), on a box **4 px outside the block**.
  The Text tool shows them too, on a selected block and on the one being edited.
* **The Subselection tool** shows and drags the same six handles, also on a text it selects
  inside a group (measured 2026-12-16; its white arrow stays the same over them). With several
  texts selected, each shows its own with either tool; dragging one resizes that text only and
  leaves it alone selected.
* **The pointer** over a handle is **the white arrow** (the Subselection tool's), with the
  Pointer and with the Text tool; elsewhere the black arrow, or the Text tool's I-beam over the
  text.
* **A left handle moves the left edge, a right handle the right edge**; the text rewraps and the
  block's height follows it (right side +40: `RIT` 187 to 227; left side -20: `LFT` 40 to 20).
* **Up and down**: a bottom corner's is ignored (+20, +30: only `RIT` +20); a top corner's
  moves the block, keeping its height (-10, -20: `LFT` -10, `TOP` 40 to 20, `BOT` 64 to 44).
* Narrowed below the text, it wraps (72 wide: three lines, `BOT` 92); dragged past the other
  side it stops **5 px wide** (one character a line), it doesn't flip.
* **Vertical text** the same, turned round: the top and bottom handles change its height and the
  columns wrap there, between words, each character one em tall (a column of 30 18-px characters
  shortened to 240 px: three columns of up to 13, "Vertical text" / "in a fixed" / "block"). The
  block is as wide as its columns; right-to-left columns keep its right edge (`LFT` 60 to 24,
  `RIT` 78 kept), left-to-right ones its left. The corners on the side the columns start from
  (right for right to left, left for left to right) move the block across; the others' sideways
  motion is ignored.
* The block keeps its size from then on. Undo step **"Resize Text"**.
* **While editing**, the top-right handle shows the width mode: a **hollow square** when the
  block keeps its width, a **hollow circle** when it grows with its text; **double-clicking it
  switches** (a 200-wide block became one line, 336.24 px, Fireworks MX's own measure). That is
  part of the edit (its step: "Text Change").

* **Scaled, rotated, skewed and distorted text** has the six handles too, on its transformed box
  (the 4 px scaled with it). A drag counts in the text's own space, before its transform: 46
  screen pixels at 92% widened a block scaled 200% by 24.88, and a rotated text follows its own
  direction (measured 2026-12-17, `probes/text_handles_scaled`; the drags are the test in
  `text_handles.rs`). Moving the left or top edge, Fireworks MX keeps `LFT`/`TOP` and puts the
  move in the matrix; FireCraft moves the block, which comes out the same.

FireCraft (`crates/ui-egui/src/text_handles.rs`, `firecraft_engine::text::resized`) does the
same for text in a block (text on a path and Fireworks CS's point text keep the plain box). Text turned
vertical (or horizontal again) grows with its text, so its columns don't wrap at the old line's
height.

* **The mouse highlight** of text is the same outline with its six handles, in red (Fireworks MX's
  `#E00000`), with the Pointer, Select Behind and Subselection tools.
* **The Scale, Skew and Distort tools' box** turns, slants and scales with a single text, also after
  saving and opening it: dragging the right side of text at 30 degrees changed only the first row of
  its matrix, in proportion (measured 2026-12-17). It runs 5 px outside the text's *lines*, as far as
  they go, not its block (Fireworks MX, plain, centered, right-aligned and turned text). Fireworks MX
  leaves more room around stroked text, by no rule found (16 and 35 px with the same 17 px stroke in
  `textTest2.png`); FireCraft leaves what the stroke takes. Text on a path and several objects
  together have an upright box (`DocState::text_quad`).

### X, Y, W and H

The Property inspector's X, Y, W and H for text are that **box, the block grown by 4 px**
(Fireworks MX: 36, 36, 155 x 32 for a block from 40,40 to 187,64; 26 wide for an 18 px vertical
column). Typing a W **scales the text** about the box's left edge, through its transform (W 155
to 200: `MTX` `M00` 1.290323, `M20` -10.451613, the block itself unchanged), undo step
"Transform"; H the same about the top. FireCraft shows and edits the same box
(`DocState::inspector_bounds`; a scaled or rotated text's box is mapped through its transform).

## Justify and Stretch

Measured in Fireworks MX on 2026-12-06 with `align.png`, `align2.png` and `align3.png` from
`crates/engine/examples/text_handles_doc.rs` (DejaVu Sans 18, which Fireworks MX finds under
Wine; blocks 300 wide or 200 tall; every alignment on two paragraphs that wrap, horizontal, right
to left and in vertical columns of both directions), saved without the texts' stored images
(`NO_IMAGES`) so Fireworks MX drew them itself. Fireworks CS6 draws them the same (the user
checked).

* **Justify** spaces out **the characters** (not only the words) so that each line fills the
  block's width, **every line, the last of a paragraph too** ("Second one" spread letter by
  letter over 300 px). A line of one character can't be spread and stays put.
* **Stretch** draws each line's **glyphs wider** to fill the width ("Stretched", a word with no
  spaces, widened; a lone "x" drawn 27 times as wide).
* **Right-to-left text** (`ORIi` 2) is each line mirrored within the span its characters cover,
  spaces ending a wrapped line left out; a justified or stretched line is mirrored across the
  whole block, so a lone character of a justified block ends up on the right.
* **Vertical columns** the same turned round, within the block's height: Justify spaces each
  column's characters from the top to the bottom, Stretch draws them taller. Centred and
  right-aligned columns are placed without the spaces ending them, and with their pair kerning
  ("Ve"), as lines are.
* A block that grows with its text isn't changed by Justify or Stretch.

FireCraft does the same for all text: lines and columns land within 1 px of Fireworks MX's,
apart from the most widened stretched glyphs (the lone "x": 5 px). Before this, FireCraft's text
layout (taken from FirePixel's, where justified text was never measured) widened only the
spaces, left a paragraph's last line as it was, and turned vertical Justify and Stretch into
overlapping glyphs.

## Compared with Fireworks MX

In a font both have, line heights match exactly and widths are usually within a few pixels, with no tuning; the
Fireworks MX used for this runs under Wine, whose font hinting differs from Windows'. Bold italic is the largest
difference (about 6 pixels wide in one test).
