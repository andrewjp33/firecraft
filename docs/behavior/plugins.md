# Bundled plug-ins (Eye Candy 4000 LE, Splat LE)

Fireworks MX ships Alien Skin's Eye Candy 4000 LE (Bevel Boss, Marble, Motion Trail) and Splat
LE (Edges) as Photoshop `.8bf` plug-ins. These are the **LE ("light") demo editions** bundled
with a new install: a few filters each, with the options listed below. The full commercial Eye
Candy 4000 and Splat products have many more filters and settings; FireCraft covers only what
the bundled LE editions offer (and what documents made with them contain). FireCraft has built-in versions
(`crates/raster/src/plugins.rs`), written clean-room from the plug-ins' published parameters and
from renders; documents keep the original parameters, so they still open with the real
plug-ins in Fireworks.

## Storage

An effect's `EffectMoaID` is `{d810e821-f86b-11d0-XXXXXXXXXXXXXXXX}` where the last 8 bytes are
the plug-in's dictionary tag with each 4-byte half reversed: Bevel Boss `4AceNide`, Motion Trail
`4AceTmde`, Marble `4AceAmde`, Edges `1GqsDegs`. Parameters are a Photoshop scripting
descriptor flattened into `external_filter_key__<code>` keys (`0x<hex>` when the 4-character
code isn't alphanumeric, e.g. `0x466c2020` = `'Fl  '`): numbers as decimal text, booleans as
`true`/`false`, TEXT values as hex ("79.91 pixels", "RGB: 100.0% 0.0% 0.0% (255 0 0)",
"Bevel: 3/x y pointy/..."), enumerations as two hex words (type, value).

Parameter names and option values come from the plug-ins' scripting dictionaries:

| Plug-in | Parameters |
|---|---|
| Bevel Boss | Bevel Width `Wdth`, Bevel Height Scale `Cntr`, Smoothness `Smth`, Bevel Placement `bvlS` (`beT0` inside / `beT1` outside marquee), Shade Interior `Fl  `, Direction `Drct`, Inclination `INcl`, Highlight Brightness `Brgh`, Highlight Size `Shrp`, Highlight Color `Clr `, Shadow Color `sdwC`, Bevel Profile `BEvl`, Darken Deep Areas `Drkn` |
| Motion Trail | Direction `Drct`, Length `Lngt`, Taper `TApe`, Overall Opacity `Opct`, Smear Color from Edges `Edg `, Draw Only Outside Selection `Fl  ` |
| Marble | Bedrock Color `BEco`, Vein Color `VEcl`, Vein Size `FEsi`, Vein Coverage `VEcv`, Vein Thickness `VEth`, Vein Roughness `VEro`, Random Seed `RndS`, Seamless Tile `TIle` |
| Edges | Edge Width `Wdth`, Margin `BrdT`, Feature Size `Scl `, Direction `Drct`, Edge Mode `Edg ` (`edM0` Lumpy, `edM1` Rough, `edM3` Halftone Dots, `edM4` Pixels, `edM5` Halftone Lines, `edM6` Torn Paper), Color `Clr `, Transparent Fill `Fl  `, Random Seed `RndS` |

Transforming an object scales the plug-ins' sizes and turns their directions with it (a FireCraft
addition; Fireworks MX leaves them, and so does FireCraft inside symbol instances): see "Scaling objects scales their effects" in effects.md.

## Oracle

Under Wine the plug-ins need `MFC42.DLL` (`winetricks mfc42`); scripted re-renders were still
unreliable there, so references come from Fireworks MX on Windows: `tools/fwmx-oracle/
plugin_test.jsf` builds a grid of shapes with one setting varied per cell (its rounded
rectangles use roundness 8, a script bug that makes self-intersecting shapes; use the circles).

Since 2026-12-07 re-saving through `tools/fwmx-oracle/fw_inspect.sh` (Wine, `~/.wine`) is
reliable for shape and alpha (Eye Candy still loses blue there; Splat Edges keeps its colours):
helloLinesBG.png and helloLinesBG2.png re-saved there are identical to the stored images. `crates/io/examples/effect_variant.rs` makes probe
variants of a reference: swap the bitmap for a test picture, change an effect's parameters
(`fx0.external_filter_key__TApe=50`), drop effects, clear the canvas (`transparent`, so the
render keeps the effect's alpha), and write FireCraft's render beside it.

## Bevel Boss (read from the plug-in, 2026-12-07)

Since 2026-12-07 the inside placement follows Eye Candy 4000's own computation, read from
`Plug-Ins/EyeCandy4000.8bf` with REA/Hopper and objdump (RTTI: `InnerBevel`,
`InnerBevel_Precision_Bevel` on the `Precision_Bevel` base that Splat's Edges shares) and checked
against the references; FireCraft's code is its own (`BevelBoss::apply_inside`,
`crates/raster/src/splat.rs`):

- Distance d: from each pixel more than half opaque to the outline of Splat's Edges (one point
  per 2 × 2 block straddling half opacity), found by passing each pixel's nearest point to its
  neighbours, nearest first (`propagated_distance`); smooth at any width, so the radial streaks of
  the old edge-line distance on 1000 px cones (eye3.png) are gone.
- Height: k = 0.3 + Height Scale/100; a pixel at d ≤ Width W gets (profile(1 − d/W) −
  profile(1)) × k × W, beyond W the profile(0) level, pixels at most half opaque 0. (The profile
  is still FireCraft's measured polynomial pieces, below; Eye Candy's curve code wasn't read.)
- Smoothness: a Gaussian exp(−(2i/(r + 1))²) with r = Smoothness/5 (sigma (r + 1)/2√2, 7.4 px at
  100), rows then columns, zero beyond the image. How the plug-in convolves depends on r (its
  blur dispatcher, 0x10031140, for the height field's floating-point image):
  - r ≤ 16 (Smoothness ≤ 80): directly, with the taps i < max(2, ⌈r⌉) cut at the first one
    below 0.1 (kernel 0x100312f0), so the kernel reaches only about ±0.76(r + 1);
  - r > 16: by FFT with the whole Gaussian.
  Until 2026-12-08 FireCraft used the whole Gaussian everywhere. That was close on most bevels
  but too soft at sharp profile corners: eye3_groove_smooth.png (Smoothness 74, a 1000 px
  groove) 98.4 → 100.0%, eye2, bevel_probe_win and soft_bevel_probe_win now exact, and
  plugin_test_windows.png 98.0 → 98.3%.
- Slope: central differences, gx = (H[x+1] − H[x−1])/2, gy likewise; n = (−gx, −gy, 1)
  normalised. Light L = (cos Direction cos Inclination, −sin Direction cos Inclination,
  sin Inclination), y down.
- Shading, each step "over" the pixel's colour with its alpha (alpha' = α + A(1 − α/255), colour
  weighted accordingly), then the original alpha restored (this is where the old fit's
  a / (a + 0.2(1 − a)) dimming of semi-transparent pixels came from):
  1. Shadow Color at Darken/100 × (1 − level), level the profile value read back from the
     smoothed height (height / (k × W) + profile(1));
  2. Shadow Color at 1 − n·L (all of it where n·L ≤ 0, and nothing else then);
  3. Highlight Color at Brightness/100 × r_z^e, r_z = 2 (n·L) n_z − L_z (Phong, viewer straight
     above), e = 3 + 2√(100 − Highlight Size). (The old fit, Blinn with 13..85, was this in
     disguise.)
  Colours are written as ⌊v + ½⌋. With Shade Interior off only the band is lit, fading over its
  first and last pixel (min(d, 1, W − d)); the flat inside is left as it is.
- Results: eye3.png 92.2 → 100.0% (mean difference 2.59 → 0.01), eye2.png 98.6 → 100.0%,
  eye3_groove.png 98.6 → 100.0%, soft_bevel_probe_win.png 97.4 → 100.0%, spectrum_wave*.png
  96.4-97.7 → 99.9-100.0%, bevel_probe_win.png 96.6 → 99.0%, plugin_test_windows.png 93.7 →
  96.5% (Shade Interior off cell 1798 → 271 pixels more than 8 levels off).

**Outside placement** (same code, measured on Wine renders of discs and rectangles with
welcomeBevel.png's settings and the probe's, red and green only since Wine's Eye Candy loses
blue): distances over the pixels at most half opaque; the profile runs from the object's edge
(x = 0) out to W (x = 1), height (profile(d/W) − profile(1)) × k × W, the lighting fading over
the last pixel (W − d); the object itself continues the edge's level and is lit with Shade
Interior, beyond W nothing is drawn; the rim keeps the composite's alpha (shadow and highlight
over the clear pixels). The plug-in's "beyond the width" heights go by the pixel's side of the
half-opaque cut, not by which side is measured: inside an object profile(0) and Shade Interior's
lighting, outside it 0 and no lighting. bevel_probe_win.png 99.0 → 100.0%, probes with
welcomeBevel's settings within 0.1 alpha on average; welcomeBevel.png redrawn by FireCraft
(`crates/engine/examples/text_rerender.rs`; the parity report shows the image Fireworks stored
with the text) 41,000 → 8,100 pixels more than 8 levels off, the rest along the glyphs, which
Fireworks MX draws slightly bolder than FireCraft.

**Speed.** The outline distances are kept for the next call while the object's alpha and the
side stay the same and the width doesn't grow, and the smoothed profile field (smoothing is
linear, so it is done before scaling by the height) while only the height, the light and the
colours change; rows run on several threads natively. eye3's 1000 px cone
(`crates/io/examples/bevel_drag_timing.rs`): first draw about 200-250 ms, then 13-22 ms a step
while dragging Height, Width (down), the light or the colours, 65-160 ms dragging Smoothness
(the blur, single-threaded speed on this VM).

### History

Until 2026-12-07 FireCraft drew Bevel Boss from a model fitted to renders (profile as
polynomial pieces through the curve's points, which stays: measured on rect_bevel_probe and
eye3_groove; the rest replaced by the plug-in's own computation above).

### Soft alpha and noise (2026-11-16, solved by the port)

`crates/io/examples/soft_bevel_probe.rs` (radial alpha ramps of slope 2/6/20 per pixel, noise
±5/±20, a flat noisy disc, a black ramp; spectrum_wave's settings and variants), rendered on
Windows (`probes/soft_bevel_probe_win.png`), and the spectrum_wave{0,10,...,100}.png series
(only the plaster texture amount differs) show:
- Noise-free soft ramps now match well (crescent error about 7 levels).
- With noise, Fireworks MX keeps the highlight in place and continuous but grainy (±20 alpha
  noise on a 2-per-pixel ramp; spectrum_wave stays smooth to 10-20% texture). FireCraft's hard
  half-opaque cut wobbles with the noise and breaks the highlight. Smoothing alpha before the cut
  makes it continuous but thin and dim; MX's stays broad and grainy, so MX lets the noise into
  the shading while locating the edge from smoothed alpha. Not solved.
- At a hard edge of a soft object (alpha 180 inside, 0 outside) MX smooths the height without
  renormalising (outside pixels count at the edge's height), which keeps a strong highlight;
  FireCraft's normalised smoothing flattens it. Switching improves both probes and
  plugin_test_windows.png (87.2 -> 88.4%) but costs ball.png 3% (99.5 -> 96.5), unexplained,
  so not adopted.
- A distance weighted by how far alpha is past 50% (ramping over 10 levels) helps slightly
  (bevel probe 140 -> 133 with plain smoothing); not adopted on its own.

## Marble (2026-12-07: read from the plug-in, every probe matches)

Sources:
- To know what to measure: Eye Candy 4000's Marble (vtable at 0x10082c68 in EyeCandy4000.8bf,
  render 0x1000e470, setup 0x1000e110) and its noise classes (`FBMField`, lattice 0x10032f80).
- To check: Wine renders of probes made with `effect_variant ... marble0` on an opaque
  400 × 300 bitmap (each setting varied, a moved bitmap, swapped and mixed colours, Seamless Tile
  at sizes 50 and 70) and on tworect.png's rectangles, with and without Seamless Tile. All match
  Fireworks MX exactly (no pixel differs); Wine's lost blue doesn't matter with these colours.

- Noise: Splat's gradient noise (the same random numbers, lattice tables and corner formula; see
  Edges) with gradients spaced over ±1 (Splat's are ±1.2 × its limit). The veins' field is a
  fractal of Vein Size cells. Its octaves are weighted 1, p, p², p³, p⁴ with
  p = 0.25 + Roughness/200; the weights are normalised, those below 0.03 dropped, the rest
  renormalised and scaled by 1.2, and the sum isn't clamped. A second field, seeded 4 higher, is
  a single octave of the same lattice at the same cell size.
- A pixel at (x, y), whole pixels from the top-left of the rectangle the plug-in is given (a
  bitmap's own rectangle, otherwise the object's visible pixels), is computed as:
  - B = clamp(|veins| + max(0, c + 0.7 − Coverage/100), 0, 1), where c is the second field;
  - v = 1 − (1 − B)^(10 − 0.09 × Thickness), with 0 in a vein's middle and 1 on bedrock;
  - colour = vein + (bedrock − vein) × v per channel, + 0.5, rounded down; the object's alpha
    is kept.
- Seamless Tile: the cell is stretched so a whole number of cells fits the rectangle each way
  (round(size / Vein Size), at least 1). Lattice corners wrap modulo that count, which doubles
  with each octave, so the pattern repeats across the rectangle.
- The plug-in's own defaults (coverage 76, thickness 4, roughness 79, white and black) aren't
  used: Fireworks writes its own (50, 30, 50, 80% and 20% grey, size 50).
- Colour math: one rounding of a direct computation, so Classic and Precise are the same.

## Edges (2026-12-07: every mode read from the plug-in and matched)

Sources: Wine renders of probes made with `effect_variant` (an opaque rectangle, a soft-edged
disc, alpha ramps; colour and Transparent Fill on and off; seeds, widths, margins, feature sizes,
an object away from the canvas corner), helloLinesBG2.png and sun.png; and, to know what to
measure, the plug-in itself (`Plug-Ins/Splat LE Core.dll`, read with REA/Hopper and objdump; RTTI
names the classes `EdgeDistressPrecisionBevel`, `EdgeHalftoneDotsPrecisionBevel`,
`EdgePixelizerDistanceTransform`, `EdgeTornPaperPrecisionBevel`, `NoiseField`,
`VariableProbabilityField`). The rules below are written as behaviour; every one was checked pixel
for pixel against Fireworks MX, and FireCraft's code (`crates/raster/src/splat.rs`,
`plugins.rs`) is its own.

Parameters as the plug-in holds them: Margin, Edge Width, Feature Size, Direction, Edge Mode
(Lumpy, Rough, Halftone Dots, Halftone Lines, Pixels, Torn Paper, in that order; the file's codes
are `edM0`, `edM1`, `edM3`, `edM5`, `edM4`, `edM6`), colour, Transparent Fill, and the Random Seed
kept in 16 bits. Patterns are anchored to the object's own image (its top-left pixel is (0, 0)),
not the canvas: a bitmap's rectangle (measured exactly). For paths FireCraft anchors one pixel
above and left of the visible pixels, the best of the offsets tried on plugin_test_windows.png
(its square matches; its Feature Size 1 halftone circles, dots under a pixel, still differ along
the edge).

**The outline and the distance d.** A pixel is inside when its alpha is above 127. Every 2 × 2
block of pixels whose corners differ gives one outline point: along each side of the block whose
two ends differ, the place where alpha (linear between the two) crosses 127.5; the point is the
mean of those places. Pixel centres are at whole coordinates, outside the image counts as clear.
d is the distance from a pixel's centre to the nearest outline point (Splat finds it by
propagating the nearest point pixel to pixel; on soft shapes a few pixels in 10,000 get a
slightly farther point than the exact nearest, up to 12 levels on a 12 px halo). Along a straight
edge the points sit half a pixel between pixel centres, so d = √(k² + ¼) rather than k.

**Compositing.** The mode gives each pixel a band coverage t (pixels less than half opaque: 1).
The plug-in returns colour mixed from the object's towards the edge colour by t and alpha mixed
towards opaque by t (Transparent Fill: alpha × (1 − t), colour kept); Fireworks MX then multiplies
that alpha by the object's own, rounded down. The band therefore keeps the object's alpha and the
inside, which the plug-in leaves alone, comes out with alpha²/255 (230 → 207).

**Random numbers.** The "minimal standard" generator: state × 16807 mod 2³¹ − 1, started at the
seed (at least 1); a number below n is the state mod n.

**Lumpy and Rough.** t = clamp(1 − (d − T), 0, 1) with T = Margin + (noise + ½) × Width. The noise
is gradient noise over a square lattice of 2 × Feature Size pixels, clamped to ±½:
- two 4096-entry tables start as P[i] = i and Q[i] = i mod 256 and are shuffled together, each
  entry i swapped with entry (next mod 4096) of the same generator;
- a list of 258 values evenly spaced from −0.6 to 0.6 is shuffled with a fresh generator from the
  same seed (entry i swapped with entry next mod 258);
- lattice corner (X, Y) uses k = Q[P[X mod 4096] XOR (Y mod 4096)] and contributes
  G[k]/2 + G[k+1]·dx + G[k+2]·dy at offset (dx, dy) from it in cells; the four corners are blended
  with smoothstep weights (3 − 2f)f².

Rough adds five such noises at doubling frequency with offsets (0, 0), (23.1, 32.3), (57.5, 69.2),
(117.4, 138.6), (202.2, 277.7) cells (before the doubling), weighted 1, ½, ¼, ⅛, 1/16 normalised to
sum 1 and multiplied by 1.33, then clamped. Exact on every probe (Feature Size 10-74, Margin 0 and
4.5, seeds 1, 123, 6689, object at (0, 0) and (57, 33)) and on helloLinesBG2.png.

**Halftone Dots and Lines.** A depth map: 1 for pixels less than half opaque and within the
Margin, (Margin + Width − d) / Width beyond it, 0 past Margin + Width. The band starts solid
(t = 1) wherever the depth is above 0; only pixels with depth strictly between 0 and 1 get the
screen. The grid has cells of Width × (1/15 + (1/4 − 1/15) × Feature Size / 100) pixels, turned by
the Direction and shifted by the seed: with the generator's first two numbers n₁ and n₂, the shift
is (2n₂/2³¹ − 1, 2n₁/2³¹ − 1) × cell size, added in grid units after turning. (This is how the seed
changes sun.png in Fireworks MX.)
- Dots: the pixel's four nearest grid corners are dots of radius
  cell × (0.1 + 1.1 × (1 − depth at the dot)), depth read bilinearly at whole-pixel positions, 1
  outside the image and on clear pixels. Within radius − 1 of a dot t = 0; in the last pixel of a
  radius t is multiplied by (distance − radius + 1).
- Lines run along the grid at whole v. With D the depth at the point of the nearest line level
  with the pixel and s = 2D² (D < ½) or 1 − 2(1 − D)², the line's half width is (1 − s)/2 grid
  units; a pixel f grid units from its middle inside it gets t = 1 − (half width − f) × cell if
  that is positive, else 0.

Exact on the probes (Width 13.1 and 30, Feature Size 74 and 20, Directions 335 and 0, two seeds)
and sun.png (79.7% before 2026-12-07, 100.0% now).

**Torn Paper.** As Lumpy, with the noise 0.9 × A + 0.1 × B: two turbulences from the same seed,
A with cells of 2 × Feature Size and B of 0.02 × Feature Size. A turbulence takes Rough's five
octaves with the amplitudes multiplied by a further 1.13, sums each octave's magnitude, subtracts
0.015 (0.03 × the ½ limit), clamps to ±½ and maps v to 2v − ½. Exact on the probe.

**Pixels.** The depth runs the other way: 0 at the outline, within the Margin and for pixels less
than half opaque, (d − Margin) / Width beyond, 1 past Margin + Width. Square cells of the halftone
spacing turned by the Direction (no seed shift) are band or object: band if the depth (bilinear,
0 off the image) is 0 at the cell's four corners and middle, object if it is 1 at all of them,
otherwise band when the depth at the pixel holding the cell's middle (rounded down) is below the
seeded value there: the lattice tables of the noise, both 0..4095 and shuffled together, give
entry Q[P[x mod 4096] XOR (y mod 4096)] / 4095 for pixel (x, y). A pixel takes the cells under
its footprint, a square one pixel wide measured in the turned grid, weighted by area (the plug-in
spells this out case by case for the eight neighbours; the area weighting matches it to within 8
levels on all but 261 of 116,000 probe pixels). Probe 99.9%.

Edges speed: building the outline and finding each band pixel's nearest point dominate (sun.png,
1191 × 1204 with a 72 px band: about 220 ms; a pixel distance transform skips pixels beyond the
band, rows run on several threads natively).

## Motion Trail (walk model, 2026-12-07)

References: `crates/io/examples/trail_probe.rs` (a 60 px ringed disc and a disc with a 12 px soft
halo, one setting per cell) rendered by Fireworks MX on Windows (`probes/trail_probe_win.png`
next to the repo, made by the user), SOLAR.png, helloLinesBG.png / helloLines.png, and Wine
renders made with `effect_variant` + `fw_inspect.sh`: bars at Taper 25–100 and all four axis
directions, a soft-edged (halo) disc with Smear on and off, and an antialiased disc at every 15°.
Fireworks MX also runs Eye Candy under Wine once `mfc42.dll` is in the prefix's `syswow64`;
shape and alpha come out right there but blue is lost (about value/20).

Structure read from Eye Candy 4000's Motion Trail: it walks the image along the direction,
keeping a running alpha and colour per column. The details below are fitted to the renders.

- The frame: the image turned to the direction (rows along it, columns across), frame cell
  (i, j) centred on image point (i + ½)u + (j + ½)v (u along the direction, v across), read
  bilinearly; at the end the walked trail is read back bilinearly into the image.
- Each step along a row of columns:
  1. The row is resampled (linearly) outward from the centre line by 1 + Taper/5000, so the
     trail narrows exponentially, (1 + Taper/5000)^−k after k steps, and softens a little each
     step. Its sides are sharp at Taper 0 and soften along the trail, as in Fireworks MX. The
     narrowing doesn't depend on Length or the object's size, so wide objects trail in curves
     converging on the centre line.
  2. The alpha loses Opacity × 255 / Length (linear fade over exactly Length).
  3. The object's pixel pulls the alpha towards Opacity × 255 by its alpha squared:
     v ← v + (Opacity·255 − v)·(a/255)². This is exact, to rounding, on the halo disc. A
     max-of-copies rule with any alpha curve is off by up to 30 levels on the halo's lower
     soft sides, because there the trail builds up over several rows of similar alpha.
- Colour: with Smear Color from Edges the colour is pulled in the same way (premultiplied lerp),
  so the trail carries the edge colour and the object is unchanged; the trail is drawn behind the
  object. Without Smear the colour follows the alpha the pixel adds, so inside an opaque object it
  moves 1/Length of the way to each pixel's colour, and beyond the object it stays; the trail is
  drawn over the object.
- The centre line: the middle of the frame columns holding the object's shape (pixels at least
  half opaque), moved by an offset that depends on the direction. Exact at the axis directions:
  0° +½, 90° 0, 180° −½, 270° −1½ columns (bars at 0°, 180° and 270° then match to rounding).
  Off the axes it follows −½ + 0.296 cos θ + 0.451 sin θ, fitted on the 15° sweep with a mean
  residual of 0.11 columns, so the off-axis trails are within 0.5–2 levels on average.
  - Open: the true rule. The plug-in builds its buffer from the floor/ceil of rotated corners,
    so it is probably integer bounds arithmetic.
  - Open: at 90° the bar's trail starts about 0.4 px left of the true centre and converges onto
    it, which no single offset reproduces (1.16 levels).
- Accuracy:
  - trail_probe_win.png: 98.1 → 99.8%.
  - SOLAR.png: 99.1 → 99.7%.
  - helloLinesBG.png: 97.7 → 100.0%; helloLines.png: 98.0 → 100.0%.
  - plugin_test_windows.png: 97.1 → 98.0%.
  - Wine probes: alpha within 0.4 levels on average with no pixel off by more than 8, for bars
    at Taper 0–100 and for the halo disc with Smear on and off.
- Speed: one pass over the frame; helloLinesBG's trail takes about 0.1 s.
- Colour math: Classic and Precise both compute in f64 and round once, because the plug-in's own
  rounding isn't known.
- Smear Color from Edges and Draw Only Outside Selection exclude each other: Eye Candy's dialog
  unchecks one when the other is checked (the user's observation in Fireworks MX). FireCraft's
  dialog does the same, and a file with both set draws as Smear alone.
- Draw Only Outside Selection (Smear off) draws the trail behind the object instead of over it,
  so the object stays as it was. Nothing is cut out at the object's soft edge: SOLAR_planet.png
  96.8 → 100.0%. The trail's colour is the carried colour, as without Smear. Before, FireCraft
  skipped the trail wherever the object had any alpha, which left a transparent gap along the
  planet's faint rim.
- SOLAR.png on Windows sometimes shows a green cast on first render; opening the effect and
  pressing Cancel re-renders it correctly (the user's observation). Check a reference for that
  before fitting colours to it.
- Superseded: the 2026-11-16 copy model (shifted shape copies taking the nearest, sigma-1
  softening). It had the narrowing and fade right but not the soft-pixel accumulation or the
  edge softness.
