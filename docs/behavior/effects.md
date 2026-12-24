# Live Effects

Effects are stored per object in `EFLv`: one `EPSv` per effect, each a list of `DCEv{DCKs key,
DCVs value}` pairs (Curves points are a `GPLv` of `GPTv{XLCf,YLCf}`), identified by `EffectMoaID`.
FireCraft parses the effects it renders (`crates/raster/src/effects.rs`); the full list stays in
the object's raw node, so saving never loses an effect.

| Effect | Status |
|---|---|
| Gaussian Blur | **exact** (FirePixel's reconstruction, adapted, Apache-2.0): sigma = `gaussian_blur_radius` (0.1-70; above 70 as 70); separable kernel to ceil(3 sigma), `f32` weights, horizontal then vertical pass each rounding down to 8 bits; colour averaged over pixels with alpha > 0 (not alpha-weighted); output ceil(2.5 sigma) beyond the object. Arithmetic and window as in Fireworks MX since 2026-12-24 ("Gaussian Blur's arithmetic", below). Above 200: no blur; the object's pixel rectangle (bounds of its pixels with alpha > 0) is filled fully opaque with the plain average of every pixel in it, transparent ones counting as white (FirePixel's rule; verified in Fireworks MX with circleBlur.png: a red circle becomes a (255, 53, 53) square. An earlier FireCraft measurement used a rectangle, whose shape can't change, and wrongly concluded the shape is kept) |
| Drop Shadow | **measured**: offset = trunc(distance x (cos a, -sin a)), hard edges at softness 0; softness = triangle filter of radius `ShadowBlur` (see below). **Knock Out** is `ShadowType` 1 (Inner Shadow is an effect of its own, not `ShadowType` 1, as FireCraft had read it): only the shadow, cut out where the object is (its alpha taken from the shadow's). Inner Shadow's Knock Out, also `ShadowType` 1: only the inner shadow, inside the object's alpha, the object's colours gone. Measured 2026-12-06 with `crates/ui-egui/examples/knockout_doc.rs` (soft-edged gradient discs): both within 1 level of Fireworks MX; Pocket_PC.png's buttons (the user found them) 96.2% to 100% |
| Hue/Saturation | **bit-exact** (Fireworks MX's routine `0x7d7433`, verified on 48 renders): byte HSL; hue byte -> whole degrees (x360/256), + `hue_amount`, back (x256/360, wraps); saturation/lightness move by (255-x)*k for k>0, x*k for k<0 (k = amount/100), truncated. Colorize is still approximate |
| Brightness/Contrast | **measured, bit-exact** (`contrast_probe.rs`: every contrast −100..100, 81 brightness/contrast pairs, 54 averages): brightness is added and clamped first; contrast then scales around the object's **average lightness**, not around 128 (below) |
| Convert to Alpha | **measured**: black, alpha 255 − Rec. 709 luma (grey and color ramps exact) |
| Levels, Auto Levels, Curves | **bit-exact** (filter probe, below): four 256-entry tables applied as `rgb[channel[v]]` (the channel's table first, then RGB's) to every pixel, alpha unchanged. Levels: input clamped to low..high, `t = (x - low)/(high - low)` raised to 1/gamma (gamma 0.1..10), output `low + t (high - low)` truncated; values read as bytes; an empty input range gives 0. Auto Levels: red, green and blue each stretched from the 0.5% limits of their histogram (pixels with alpha > 0). Curves: flat before the first point and after the last; between them cubic segments whose inner handles lie along the line joining the neighbours, half the distance to each, flattened adaptively and sampled with rounding (FirePixel's reconstruction) |
| Blur, Blur More, Sharpen, Sharpen More, Find Edges | **bit-exact** (filter probe): 3x3 integer filters on straight (not premultiplied) values, alpha included (Find Edges keeps each pixel's alpha), division towards zero, clamped. Blur: neighbours 1, centre 8, /16; Blur More: centre 4, /12; Sharpen: neighbours -1, centre 18, /10; Find Edges: neighbours 1, centre -8. As Live Effects Sharpen and Sharpen More draw identically (no `sharpen_amount` stored: strength 1); the Filters menu uses strengths 4 and 8 (FirePixel; not yet checked in Fireworks MX). The filters stay inside the object's rectangle (a bitmap's own rectangle, not just its visible pixels: Blur fills the transparent corners of a 96x72 bitmap but never goes beyond it) and repeat its edge pixels; **the colour stored in transparent pixels takes part** (green transparent pixels give a green fringe) |
| Unsharp Mask | within 2-4 levels: where a channel (alpha too) exceeds its Gaussian-blurred value by more than the threshold it gains `(round(amount% x 255) x difference) >> 8`. Fireworks MX's blurred reference isn't FireCraft's Gaussian (on a smooth ramp MX's sharpening steps unevenly, e.g. +4, -0, +2 on neighbouring pixels); not yet found |
| Invert | 255 - v. **Measured, bit-exact**: on semi-transparent pixels Fireworks MX draws the inverted pixel over the original. Alpha A = a + round(a(255-a)/255) (60 becomes 106); colour o + (i - o)·a/A with the step truncated toward zero (o original, i inverted), so faint pixels land near the middle: alpha 1 gives about 128 whatever the colour. Fitted with `crates/io/examples/stack_probe.rs` on SOLAR.png's sun (white at every alpha) and supermarket.png's shading (black at every alpha), every pixel exact. This decides Auto Levels after Invert: one straight-colour 254 at alpha 1 used to stretch SOLAR's sun to the wrong range. Precise colour math: the same blend in f64, rounded once (up to 3 levels apart on very faint pixels, where MX rounds the new alpha first) |
| Color Fill | **Measured** (`crates/io/examples/color_fill_probe.rs`, MX's 13 modes at 100% and 50% on alpha 5..255): the fill is composited onto the pixel with the pixel's own alpha (W3C: it shows through unblended where the pixel is faint), and the pixel keeps its alpha. At 100%: round(((255 - a)·fill + a·B)/255) with B the mode's rounded blend, bit-exact in every mode. Exceptions: Invert and Tint draw their blended result over the pixel (at 100% alpha doesn't matter); MX's Erase fills as Normal. Partial opacities are bit-exact too since 2026-12-24 (Normal and Invert at 1..100%; the byte steps are in [blend-modes.md](blend-modes.md), "Onto semi-transparent pixels"). Fireworks MX takes the opacity as a byte (50% is 127). Precise colour math: the same compositing in f64 with the exact opacity (50% is 0.5) and the blend not rounded before mixing, rounded once; within 1 level of Classic (2 on very faint pixels at partial opacity; 2-3 for Hue/Saturation/Color/Luminosity, whose blends differ in Precise anyway). **Fireworks CS6** (measured 2026-12-24, same probe) has all its modes here with the formulas it blends objects with ([blend-modes.md](blend-modes.md#fireworks-cs6s-modes)), except that Linear Dodge, Vivid Light, Linear Light, Pin Light and Hard Mix fill as Normal; FireCraft draws those five the same way and leaves them out of the list. CS6 does list them and saves their number; a file with one shows the mode's name in FireCraft, draws as Normal, and keeps the number when saved. This looks like a CS6 bug (the same modes work as object blend modes), kept on purpose so that files look as in CS6; also seen by hand in CS6 with Vivid Light and #C8C8C8. FirePixel differs: it draws the modes' real blend here, through its object blending. Every mode is exact at 100% and 50% (Fuzzy Light within 1), and Hue and Erase at every opacity from 1 to 100%. Hue, Saturation, Color and Luminosity count the opacity twice: the blend at the opacity, then drawn at it again (50% goes a quarter of the way). **Erase** (opacity `o`, pixel alpha `A`, bytes): `o2 = r(o*o)`, `left = r(A*(255-o))`, the color moves `255*o2/(o2+left)` of the way to the fill, and that is drawn at `o` as with Normal; on an opaque pixel o³/(1-o+o²), a sixth at 50% and nothing below about 13%. Dissolve fills some pixels, by chance, as Normal and leaves the others |
| Grayscale (FireCraft) | Adjust Color > Grayscale: each pixel's luminance (sRGB to linear light, Y = 0.2126 R + 0.7152 G + 0.0722 B, back to sRGB), so colors keep their perceived lightness (pure blue 76, red 127, green 220). Stored as Hue/Saturation at saturation −100 plus a `firecraft_effect = grayscale` parameter: Fireworks MX keeps the effect (and the parameter, on re-save) and shows its own desaturation, HSL lightness (51 for 102,48,0 where Grayscale gives 63). Edited in Fireworks MX it becomes that Hue/Saturation: Fireworks MX keeps the parameter but renames the effect "Hue/Saturation..." and stores the new values, so FireCraft reads it as Grayscale only while the name is "Grayscale" and the values are still saturation −100, hue 0, lightness 0, no colorize (minions_banana2_gray.png: edited to −60 in Fireworks MX, now drawn as that, pixel-identical) |
| Glow / Inner Glow | **measured** (oracle probes, below): `BevelType` 4; color `OuterBevelColor`, offset `GlowStartDistance`, opacity `BevelContrast`, softness a triangle filter of radius `MaskSoftness`, the alphas it starts from `EdgeThreshold`. **Glow** is exact at softness 0 and 3 for every width and offset tried, and within 3 levels on 99-100% of the pixels at softness 6. **Inner Glow** is exact on straight edges when hard; its band round curves and inner corners still differs |
| Motion Blur, Radial Blur | approximations |
| Inner/Outer Bevel, Raised/Inset Emboss (`BevelType` 0-3) | **Fireworks MX's formulas + measured**, see bevel.md: within 2-8 levels without softness; mitred corners with softness still differ |
| Eye Candy 4000 LE / Splat LE (Bevel Boss, Motion Trail, Marble, Edges) | built-in versions, see plugins.md: Bevel Boss fitted to Fireworks renders, the others first versions |
| PS Live Effects (Fireworks CS's "Photoshop Live Effects") | all ten layer styles, measured against Fireworks CS6: see [ps-live-effects.md](ps-live-effects.md) |

Effects see the whole object, including parts outside the canvas or the visible area (a blur
at the canvas edge fades to half, not less), so FireCraft rasterizes the object over the output
area grown by the effect's margin.

Measuring an effect: script it with `dom.applyEffects({category, name, effects:[{EffectMoaID, ...}]})`
on a test shape in Fireworks MX (`tools/fwmx-oracle`), save, and fit FireCraft's output to the
saved render.

**Glow probe.** White 30×40 blocks at alpha 1, 4, 16, 64, 127, 128, 192 and 255 in one bitmap, given
`ref_fw_images/minions_banana2_glow.png`'s Glow (width 5, 65%, `#df0000`) by `dom.applyEffects` at
softness 0 and 12, saved by Fireworks MX and compared pixel by pixel. That file (a WebP's soft
floor shadow, which glows in Fireworks) and gym, gym2, gym3 and circles_hi now match at 100.0%.

**Glow with an offset** (2026-12-24, `crates/io/examples/glow_probe.rs`, `probes/glow_offset_mx`: a shape with
opaque, half-transparent and faint parts and a hole, 7 widths and softnesses at offsets -50 to 10; Fireworks CS6 draws the same, pixel for pixel). With
d the Euclidean distance to the object:

- The object is every visible pixel of alpha `EdgeThreshold - 1` or more. Fireworks stores 1 with a Glow, so
  every visible pixel. The threshold is taken as a byte: 0 leaves only fully opaque pixels. FireCraft
  stored 0 until 2026-12-24, so a Glow made in it over soft edges looked different in Fireworks MX; such
  files are now drawn as Fireworks draws them.
- Hard, the coverage is `clamp(offset + width + 1 - d, 0, 1)` beyond the offset. Softened, it is a hard band
  up to `offset + width + 1`, put through the triangle filter and faded out at its reach with
  `clamp(offset + width + softness + 1 - d, 0, 1)`.
- Only at offset 0 are the visible pixels filled too, whatever the threshold (the glow shows through
  semi-transparent ones). Those too faint to be the object (threshold above 1, or 0) are filled from
  `d >= width + softness + 1` on, so a softened glow dips between its band and them (`blur_probe`, `SET=3`:
  softness 2, 4 and 8 leave 1, 3 and 7 px unfilled before the triangle filter). A width of 0 follows the same rules: with no offset it turns faint pixels solid
  (a soft shadow inside a glowing symbol becomes a hard shape, mechscene3.png's robots; the faintest pixels
  of a scaled symbol show, [symbols.md](symbols.md)), and with one it leaves a dotted outline round curves.
- The offset can be negative (typed: the slider starts at 0). The picture is the object's rectangle grown
  by offset + width + softness, and **when that is negative the object itself is cut** by so much on each
  side. Fireworks MX can't save a document in which nothing is left; FireCraft draws nothing there.
- That rectangle (measured on 20 kinds of objects, `probes/glow_crop_mx`) is what shows of a path, text, group
  or symbol, but bitmaps count whole, also inside a group or symbol: a symbol of a bitmap turned 45 degrees
  is cut from its square's empty corners, so often nothing visible goes. Effects before the glow grow the
  rectangle by their full reach whether or not that shows (a shadow of 10 and 4 at 315 degrees by 11 to the right
  and down). Where the cut still leaves some of that reach outside the object, Fireworks MX keeps twice as much
  of it (7 px less 6 keeps 2). FireCraft does all this too.

**Gaussian Blur's arithmetic** (2026-12-24, `crates/io/examples/blur_probe.rs`, `probes/blur_flat_mx`: a flat
opaque square at 80 radii and a detailed picture at 40; read from Fireworks MX's code, `0x7d503c` and
`0x7d5f00`). Found through emoji4_p2_mx.png, a blur of 1.2 under a Glow of threshold 0.

- The weights are `f32` (with 6.28318 for 2 pi), but the sums are double precision, so **an opaque area stays
  opaque** at every radius. FireCraft summed in single precision and left alpha 254 at 176 of 300 radii. A Glow
  of threshold 0 starts from alpha 255 only, so it found no object: its width did nothing, and an offset made
  it disappear.
- Green and blue are divided by the weight rounded to `f32`, red by the unrounded one, so green and blue lose a
  level per pass at some radii. All 80 flat squares are exact, red, green, blue and alpha.
- The blur's window is cut at the edge of the picture and its weights renormalized. The picture is what all of
  the object's effects need together: with the blur alone, the object and ceil(2.5 sigma) around it. A larger
  one makes the blur's rim fainter by up to 3 levels, so a Glow after a blur changes the rim slightly.
- Open: at some radii Fireworks MX leaves out the outermost row or column of the rim (alpha 1-2) on some sides.
  A Glow of threshold 1 starts from those pixels, so there it can be a pixel larger in FireCraft.

**Inner Glow with an offset** (same probe, `SET=3`). It starts from every visible pixel. A width below 2
draws as 2. With no offset the softened glow doesn't fade towards the edge. A negative offset moves the
band out by at most a third of the width (rounded down). With any offset the glow is painted over the object
at the object's alpha, which makes semi-transparent pixels more solid (100 becomes 161). Odd widths give
a band of even width when there's an offset (3 gives 2; 5 gives 6 and starts a pixel sooner). Not
matched: widths 7 and 9 are up to a pixel wider still at some offsets, and round curves and inner corners
Fireworks MX's band isn't Euclidean (84-98% of the pixels when hard, less when softened).

**Effects of a rectangle.** A rectangle primitive's record (`PTHv > PRIv`) carries its own copy of
the effect list (`EFLv`, between `MTXv` and `RCTv`), and Fireworks MX takes a rectangle's effects from
there: FireCraft wrote only the path's copy, so a rectangle saved by FireCraft opened in Fireworks MX
with no effects (smoke_fc.png: 4 rectangles, 0 effects each; 2 each once written).

**Effects in a text's stored image.** Fireworks draws a text object's Live Effects into the image
it stores with it (`IMGv`; a glowing text made in Fireworks MX by script stores the glow). An
unedited text shows that image as it is; FireCraft used to apply the effects a second time (gym's
text glow was twice as dark). Changing the text's effects draws it afresh first.
FireCraft writes text it has drawn the same way, with the effects in the stored image, so the file
reopens unchanged (in FireCraft and, by the same rule, in Fireworks).

**Softness of shadows and glows.** A triangle filter of the softness's radius along each axis, truncating to whole
levels per pass in Fireworks MX color math and keeping fractions in FireCraft's (FirePixel's measurement), so an Inner Shadow of softness 4 ends exactly 4 pixels in. Shadow offsets
are truncated, not rounded. `innerShadowZero.png` matches Fireworks MX with no differing pixels. Fireworks MX's popup
puts Inner Glow's width back to 2 if set to 0 or 1; Glow and Inner Shadow have no such minimum.

**Filter probe** (`crates/io/examples/filter_probe.rs`, 2026-11-14). Fifteen settings (none, Blur, Blur More,
Sharpen, Sharpen More, Find Edges, three Unsharp Masks, Auto Levels, two Levels, two Curves, Invert) on three
96x72 bitmaps each: a colour-ramp ellipse with a soft edge on transparent black, the same with green
transparent pixels, and an opaque ramp rectangle in 40..200. Saved through Fireworks MX
(`fw_inspect.sh`) and compared cell by cell with `crates/io/examples/cell_compare.rs`. Everything but Unsharp
Mask and Invert matches every pixel. Fireworks MX fills in a new filter effect's `name` and `category` itself
(`dom.applyEffects` with just the MoaID: "Blur", "Blur More", "Sharpen", "Sharpen More", "Unsharp Mask...",
"Find Edges", "Auto Levels", "Levels...", "Curves...", "Invert"); Curves gets four empty point lists,
Unsharp Mask no values (its dialog supplies them; FireCraft uses FirePixel's 50%, 4.1, 0).

**Brightness/Contrast** (`crates/io/examples/contrast_probe.rs`, 2026-12-18, probes/contrast). One
average for the whole object and all three channels: 0.3 red + 0.6 green + 0.1 blue over every pixel with
alpha above 0, each counting the same however faint it is (alpha 1 like 255, alpha 0 not at all), taken
before brightness is added and rounded to a whole level. So contrast turns a dark object white once
brightness lifts it past its own average: head.png's text (average 77, settings 47/94). An earlier
measurement used only a full grey ramp, whose average is 128, and took 128 for a constant.

* Contrast 0 to 99 moves a value away from the average by a percentage of its distance, from a table
  (`CONTRAST_STEPS`): 1 at 1, 25 at 20, 100 at 50, 400 at 80, 840 at 94, 980 at 99. Halves round away
  from the average.
* Contrast below 0 moves it toward the average by that percentage, computed as distance x 0.01 x
  contrast in floating point, halves going toward the average; −100 makes everything the average.
* Contrast 100 makes every value from the average up 255 and the rest 0.
* Alpha never changes, and colour changes the same at every alpha.

**Unchecked**: the filters on objects other than bitmaps (paths, text) work on the visible pixels' rectangle.
Also which pixels Brightness/Contrast averages when the Filters menu is used with a marquee: FireCraft takes
the whole bitmap. Fireworks MX's script call (`dom.filterSelection`) ignores a marquee set with
`dom.setSelectionMask`, so this needs a test through its menus.

**Filters menu.** The same effects applied for good: to the selected pixels of a bitmap (blended in
through the selection's soft edge), otherwise to each selected object. Objects that aren't bitmaps are
first turned into bitmaps of how they look (Live Effects drawn in), after Fireworks' question "Applying
filters will convert the selection to a bitmap. Continue?". Filters that grow the image (Gaussian Blur)
grow the bitmap. Popups preview on the canvas; Repeat Filter (Ctrl+Alt+Shift+X) reapplies the last one
with its settings, which its popup also starts from next time. FireCraft's Filters menu lists every effect of the Property
inspector's "+" menu, in the same categories and order: Fireworks MX's leaves out Bevel and Emboss,
Shadow and Glow and Color Fill, and FireCraft adds those and PS Live Effects (end of Other). Shadows,
glows and outer bevels grow the bitmap to hold what they draw outside it.

## Scaling objects scales their effects

As in Fireworks MX, transforming an object changes its Live Effects' values so they keep their
look at the new size (`scale_effects`, `crates/doc/src/effects.rs`; measured in MX with
`dom.scaleSelection`/`rotateSelection`/`reflectSelection` and "transformAttributes",
probes/effect_scale):

* **Sizes** scale by the square root of the area change (√|det| of the transform) and are rounded to
  whole pixels, halves up. This applies to shadow distance and softness (Drop and Inner Shadow),
  bevel width, softness and light distance (Inner and Outer Bevel, Emboss), and glow width, softness
  and offset (Glow, Inner Glow). At 50% a 4 px glow with 4 px softness becomes 2 and 2; at 50% x
  100% a softness of 4 becomes 3 (4 x 0.707) and a distance of 8 becomes 6.
* **Directions** follow the transform: a shadow's angle and a bevel's light angle. Rotating 90°
  clockwise turns a 315° shadow to 225°, as does a horizontal flip, and squeezing to 50% wide makes
  it 297°. MX writes a shadow's angle as the new direction's (-180, 180] angle plus 360, so a 0°
  shadow squeezed comes out as 360 and a 90° one as 450. FireCraft writes the same values. A light
  angle stays within 0..360.
* **Everything else keeps its values in MX.** Gaussian Blur's radius stays 8 at 50%, and so do
  Unsharp Mask's and color adjustments' values. Moving changes nothing, and neither does a
  perspective (distort) transform, which keeps stroke widths too.
* **PS Live Effects (a FireCraft addition).** CS6 leaves them as they were (Fireworks MX doesn't
  have them). Measured with "transformAttributes" (probes/effect_scale/cs6): shadow, glow, bevel,
  satin, overlay and stroke values stay through a 50% scale, 100% x 200%, a 90° turn and a flip, and
  CS6 draws them at those sizes, while a Drop Shadow on the same object goes from 10/4 to 5/2 and
  turns. FireCraft scales their sizes to whole pixels, within CS6's ranges: shadow distance and
  size, glow size, bevel size and soften, satin distance and size, stroke size (at least 1 px),
  and the pattern overlay's offset and Scale (which sizes the pattern). Other percentages stay;
  the gradient overlay's already go by the object. Angles turn, except those using the global light.
* **Bundled plug-ins (a FireCraft addition).** MX leaves the plug-ins' values as they were (measured
  on Motion Trail, probes/effect_scale/plugins.js: 40 px at 30° stays through a 50% scale and a 90°
  turn). FireCraft scales their sizes like the built-in effects, but keeps two decimals (as the
  plug-ins write them) and their own limits: Bevel Boss's Bevel Width (1..500 px), Motion Trail's
  Length (1..1000 px), Marble's Vein Size (3..1000 px), and Splat Edges' Edge Width (1..500 px),
  Margin (0..200 px) and, in the Lumpy, Rough and Torn Paper modes, Feature Size (their noise cells
  are 2 × Feature Size pixels; in the halftone and Pixels modes the cells already follow the Edge
  Width). Lengths kept in another unit keep it ("1.50 inches" at 50% is "0.75 inches"). Two
  percentages work in pixels and scale too, in whole numbers up to 100: Bevel Boss's Smoothness (a
  blur of Smoothness / 5 px whatever the bevel's width: 50 at 50% becomes 23) and Motion Trail's
  Taper (narrowing by so much a pixel, so it goes the other way: 40 at 50% becomes 80). Past 100 the
  look can't be kept: a Smoothness of 50 at 300%, or a Taper of 60 at 50%. Directions turn: Bevel
  Boss's light, Motion Trail's and Edges' Direction. Seeds, the other percentages and colors stay.

This covers every transform: Numeric Transform, the Scale, Skew and Distort tools, Rotate and Flip,
the Property inspector's W and H, Align panel sizing and Image Size. With Image Size, a 10 px shadow
at 50% is 5 px. A group's own effects and its members' effects scale; so do a mask group's own, its
content's and its mask's. A symbol instance's own effects scale, and its symbol keeps its values:
the instance draws the symbol's effects scaled by its matrix, so a 4 px glow in a symbol shows as
2 px in a 50% instance, just as in a 50% group (as in the reporter's scalingEffects.png).
Inside an instance only the effects Fireworks scales do, so its files look the same here: at 50%, a
symbol's 40 px Motion Trail stays 40 px in MX and a 20 px PS Live Effects stroke 20 px in CS6
(measured, probes/effect_scale/inst and cs6/inst). Values only
keep whole pixels, so repeated scaling drifts as in MX: 10 at 50% twice is 5, then 3.

**Scale Attributes.** Numeric Transform (Ctrl+Shift+T) has Fireworks MX's Scale Attributes checkbox,
in all three modes (Scale, Resize, Rotate; Constrain Proportions only in the first two), checked by
default. Unchecked, only the shapes change: stroke widths, the fill's gradient or pattern handles
(and texture origin) stay where they were on the canvas, and effect values stay, through a turn too
(measured in MX: a 50% scale or a 90° turn without it keeps an 8 px stroke, a gradient's handles at
20..220 while the object shrinks to 70..170, and a 10 px shadow at 315°; objects scaled together
move away from their gradients). Text is drawn through its matrix either way. Like MX, the dialog
remembers the checkbox and opens in the mode it was last confirmed in; FireCraft keeps the checkbox
between sessions too (`scale_attributes` in the preferences).

**Scale strokes and effects** (Preferences > Editing, on by default; `scale_strokes_effects`) does
the same for the other transforms: the Scale, Skew and Distort tools, Rotate and Flip, W and H, and
Align panel sizing. Off, stroke widths and effect values stay, through a turn too, while gradients,
patterns and the texture origin follow the object. Image Size always scales everything. Fireworks
MX has no such setting. CS6 has it (Preferences > General), but there it only affects the transform
tools (measured, 200 x 120 object with an 8 px stroke and a 10/4 shadow): off, the Scale tool keeps
stroke and shadow and also leaves the gradient's handles where they were on the canvas; W from 200
to 100 still makes the stroke 6 and the shadow 7/3 at 297°; Rotate 90° still turns the shadow.

**Textures** keep their pixel size in Fireworks, only their origin follows the object (pattern fills
scale with their handles). **Scale textures** (Preferences > Editing, off by default;
`scale_textures`) makes them scale and turn with the object, Image Size included; Numeric Transform
has its own **Scale Textures** for one transform, which starts as the preference is. Either works
whatever the stroke and effect settings are. See [strokes.md](strokes.md#scaled-textures).

## Last settings and Defaults

Fireworks MX keeps its tools' last settings between sessions (`Fireworks MX Preferences.txt`:
`BrushCurrentColor`, `FillCurrentColor`, `WandToolTolerance`, `EraserToolDiameter`, `Text_Font`...).
FireCraft keeps everything new objects and the painting tools take from the tool options (colors,
stroke category, size, edge and texture, fill category and gradient, Gradient tool, text formatting,
Eraser, Paint Bucket, Magic Wand and Marquee settings) under the storage key `firecraft.tools`, and
each effect's last confirmed settings under `firecraft.effects` (`crates/ui-egui/src/tool_settings.rs`).
A newly added Live Effect, or a Filters menu popup, starts from the settings last confirmed with OK for
that effect (Cancel forgets them); Live Effects and the Filters menu share them. Every effect popup has
a **Defaults** button (a FireCraft addition) that puts all its settings back to Fireworks' defaults.
Textures and patterns are stored by name and looked up once their folders are read.

## Parameters (FireCraft)

A FireCraft feature in the dock's place of Fireworks MX's Answers panel (help from a Macromedia
web service long gone). Shift+click a setting's name in a Live Effect's settings popup (PS Live
Effects too, a sub-effect's name for its on/off box) and it becomes a parameter: its name turns
bold and it appears in the Parameters panel with the same control (slider, number, checkbox,
color, list), so settings that matter can be found and changed later without hunting for the
object. Shift+click again to remove it. The Filters menu's popups (destructive) have no
parameters; Levels, Curves and PS Live Effects' gradient and pattern aren't offered yet.

- Each parameter is marked in its own effect (`firecraft_param__<setting>`,
  [fireworks-png.md](../fireworks-png.md#firecraft-extensions)), so it is saved with the document
  and kept by Fireworks MX through a re-save, even when the effect is edited there, or when
  another effect is added in its Property inspector.
- With several objects selected, Shift+click makes one parameter per object (they aren't linked).
- Copies don't share parameters: Duplicate, Clone, Alt+drag, Paste while the original is still in
  the document, Duplicate Symbol, Paste Attributes, and the copies in other frames when a layer
  stops sharing its objects across frames (to all frames) leave them out. Cut then Paste keeps them (the object moved); pasting into another document
  keeps them too.
- The panel lists the document's own parameters and those of the symbols its instances show,
  nested symbols included; a Symbol Editor lists the symbol's and its nested symbols'. One order
  (rank) covers them all.
- In the panel: drag a row by its grip to move it; double-click the name (or right-click >
  Rename) to rename; the pencil button selects the object (opening its symbol in the Symbol Editor
  when it's in one) and opens the effect's settings popup, PS Live Effects on the parameter's
  sub-effect page, the setting's name drawn heavier for a moment (in its own colour, easing back
  to bold over a second, which outlasts the popup's opening) so it stands out among other bold
  names; the trash button removes the parameter (the setting keeps its value).
- A change in the panel is one undo step, recorded when the mouse button is released ("Edit
  Parameter"). Marking in the popup of an effect that was already there is a step of its own ("Add
  Parameter" / "Remove Parameter", before the popup's "Edit Effect"), so Cancel keeps it (the
  user's model: marking and editing are separate); in the popup of an effect just added, it goes
  with the effect when the popup is cancelled.
