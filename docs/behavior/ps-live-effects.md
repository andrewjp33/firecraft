# PS Live Effects (Fireworks CS's layer styles)

Fireworks CS (CS3 onward) has a Live Effect called "Photoshop Live Effects": one entry in the
effects list holding up to ten layer-style sub-effects. FireCraft renders and edits it under the
name **PS Live Effects** (`crates/raster/src/psfx.rs`, editor `crates/ui-egui/src/psfx_ui.rs`).
It started from FirePixel's port (`fp-effects/src/photoshop.rs`, `ps_relief.rs`) and was then
measured against Fireworks CS6 under Wine (2026-12-09). The probe sheets are in
`~/Documents/work/probes/psfx_cs6/`. Each one is a FireCraft-written file and its `cs6_` re-save,
whose flat image is CS6's render. `crates/io/examples/psfx_probe.rs` rebuilds them:

| Sheet | Contents |
|---|---|
| `probe1` | a soft-edged multicoloured disc with a 50% square, one case per cell (all sub-effects) |
| `kernel2` | a hard 40 x 40 square: blur sizes, spread/choke, glow range and technique, strokes |
| `grad1`, `grad2` | gradient overlays on a 160 x 20 bar and a 100 x 100 square: curve, types, angles, alignment |
| `satin1` | satin on the square, linear and Gaussian contours |
| `bevel1` | Bevel and Emboss on the square, light from the right, normal white/black at 100% |

Compare one with `cell_compare cs6_<sheet>.png 180 180`. The user's reference
`ref_fw_images/psLiveFX_cs6.png` (all ten on) renders 100.0%.

## Storage

`EffectMoaID` `{8eeadf50-9efe-11da-a7460800200c9a66}`. CS6's files store
`mkbFile_WriteOnly_TemporaryEffectUiName` = "Photoshop Live Effects", `EffectIsVisible`,
`EffectMoaID`, `Dict` = 10 and one `&`-separated record per sub-effect under its layer-style name
(`dropShadow`, `innerShadow`, `outerGlow`, `innerGlow`, `bevelEmboss`, `satin`, `solidFill`,
`gradientFill`, `patternFill`, `stroke`). The fields of each are in `psfx::fields`. Colours are
`RGBColor;r;g;b` (0..255 floats). Contours are `count$$x;y;smooth$...`, where a third value of 0
marks a corner point. Gradients are `name,customStops,4096$colours$opacities,loc$mid$userStop$color,...,opacity$loc$mid,...`.
Glows keep `opacity:choke:size:noise:jitter:range` in one field.

A script-made effect (`dom.applyEffects` with only the MoaID) has no records: CS6's dialog writes
them once used (`name` "Photoshop Live Effects", `category` "SpecialFill", `TopLeft`/`BottomRight`
"0 0" in the script view). FireCraft writes all ten records when the effect is added, switched
off, with the dialog's (Photoshop's) defaults (`psfx::DEFAULTS`). Editing rewrites only the field
that changed, so unknown values (gradient strokes, pattern IDs) survive. CS6 renders
FireCraft-written records (all probe sheets are FireCraft files).

New effects store "PS Live Effects" as `mkbFile_WriteOnly_TemporaryEffectUiName`. CS6 doesn't
read that key (tested 2026-12-09, probes in `psfx_cs6/names/`): with "PS Live Effects" or an
empty name it finds the effect by its MoaID, renders the records, and writes "Photoshop Live
Effects" back when it saves. Fireworks MX, which lacks the effect, shows the stored name with an
asterisk in the effects list and warns about the missing effect when the document opens (the
user's observation). Effects read from a file keep the name stored there.

## Order

From the bottom up: drop shadow, outer glow and the outside part of an outer bevel/emboss sit
behind the object, in that order. The outside band of a stroke lies directly under the object.
On the object itself the order is pattern overlay, gradient overlay, colour overlay, satin, inner
glow, inner shadow, then the inside of the bevel, then the inside band of the stroke. Interior
effects keep the object's alpha. CS6 doesn't apply them a second time by alpha: the bevel and
satin are as strong on a 50%-alpha pixel as on an opaque one.

## Measured rules

- **Blur** (shadows, glows, satin, bevel height): a triangle filter of radius max(1, size - 1)
  (weights 1..r+1..1 per axis), rounded once after both passes. Exact for sizes 1-50.
- **Shadow offset**: (round(-d cos a), round(d sin a)), with halves rounded up and the shadow on the
  side opposite the light.
- **Spread / choke**: the matte grows by d = round(size x spread%) pixels, and the remaining
  size - d blurs it. Growing first makes the matte solid: any covered pixel counts as inside, with
  the edge placed inside the outermost partly covered pixel by its alpha (`psfx::edge_distance`).
  This is exact on straight edges. Corners in CS6 are a slightly polygonal circle (up to ~60
  levels on a few corner pixels).
- **Glow range**: value = round(m x 255 / R), with m the unrounded blurred matte and R =
  round(range x 255 / 100) (50% → 128, 25% → 64).
- **Precise glow technique**: a straight ramp from the edge, (size + 1 - k) / (2 (size + 1 - sp))
  on the k-th pixel out (0.5 at the edge), then the range stretch. Here spread or choke (sp, whole
  pixels) steepens the ramp instead of growing the matte.
- **Layer knocks out drop shadow** has no effect: CS6 shows the shadow through semi-transparent
  pixels either way.
- **Stroke**: coverage = clamp(width + 1 - d) with d measured from the sub-pixel edge, so a 3 px
  stroke is exactly 3 full pixels, and a centred 5 px stroke has 2.5 per side. Outside: a solid
  matte (object plus band) under the object, which shows through soft and semi-transparent
  pixels. Inside: every partly transparent pixel plus *width* pixels into the opaque ones, painted
  over the object. CS6 ignores the stroke's blend mode (a multiply stroke draws its plain colour).
- **Gradient overlay**:
  - Box: the box of the pixels at least half covered ("align with layer"), or the object's own
    rectangle when not aligned (a bitmap's transparent margin included).
  - Direction: the angle moves linearly along the box's sides (0° = middle of the right side,
    45° = corner), and the gradient runs from the centre to that point. On a square, 30° aims at
    33.7°, length 60 (`psfx::gradient_vector`). Radial uses that length as its radius.
  - Sampling: at the pixel's top-left corner.
  - Curve between stops: 0.5 (t + smoothstep t) (FirePixel's, confirmed). A midpoint stored on
    the first stop changes nothing (25/50/75 render the same). One on the second stop is
    unchecked, and FireCraft ignores midpoints.
- **Bevel, Smooth**: FirePixel's height-map model (tent blur of radius size - 1, gain depth x
  size, lighting with altitude) matches CS6 within ±1 on hard edges for every size, depth,
  altitude, angle, softening and direction tried. The outside part stops where the height and
  the pixel to its left are both 0.
- **Bevel, Chisel**: signed sub-pixel edge distance (only opaque pixels inside, only clear ones
  outside), slope depth x size / (2 (size + 1)).
- **Gloss contour**: the shading as 0..1, with a flat surface at 0.5 (highlight above, shadow
  below), goes through the curve and is split again. Contours are natural cubic splines broken
  at corner points (Cone is straight lines).

## Not matched yet

- **Satin with a curved contour** (the default Gaussian): CS6's two edges come out asymmetric
  (one sharper, one shifted about a pixel), which no "contour per shifted mask" model reproduces.
  Linear contours are exact. On the disc the default satin is within 5 levels.
- **Pattern overlay**: the layer-style patterns are Adobe's and aren't shipped. FireCraft draws
  a stand-in tile from the pattern's name (FirePixel's: soft circles for "Bubbles", otherwise
  checks, stripes or grain picked by a hash of the name). The record keeps the pattern's name
  and ID. The file has no pattern pixels: CS6 looks the ID up in its `Required/Default
  Patterns.pat` (Photoshop's 12 old defaults). CS6's dialog has no pattern choice at all (its
  Pattern Overlay page has only blend mode, opacity and scale), and it omits contours, gloss,
  altitude and textures too. The feature exists mainly for imported PSD files. Reading `.pat`
  files is on the roadmap (item 14).
- **Noise and jitter**: noise lowers the matte per pixel by a fixed hash (unmeasured; CS6's
  noise is random). Jitter isn't drawn.
- Glows with a gradient instead of a colour draw the colour. Gradient and pattern strokes draw
  their colour, and their sub-record is kept.
- **Corner shapes** of spread, strokes and Precise glows (CS6's polygonal circle).
- **Outer bevel and emboss on soft edges** (92% on the disc). Chisel on soft edges reaches 92%.
- The global light is taken as 120° (`useGlobalAngle`). CS6's actual document global angle is
  unchecked.
- Stroke Emboss isn't drawn. An inner glow with both Center and Precise is a guess (the edge ramp's
  complement).

## Colour math

Classic ("Fireworks (exact)") rounds where CS6 does: blur results, mixes, opacities as bytes.
Precise keeps everything in f64 and rounds once when the pixel is stored. A test checks that the
two differ only by rounding (≤ 4 levels premultiplied with all ten sub-effects on).
