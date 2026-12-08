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

## Bevel Boss (inside: read from the plug-in, 2026-12-07; outside: fitted)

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
  100; the plug-in convolves by FFT over the image padded with zeros), rows then columns.
- Slope: central differences, gx = (H[x+1] − H[x−1])/2, gy likewise; n = (−gx, −gy, 1)
  normalised. Light L = (cos Direction cos Inclination, −sin Direction cos Inclination,
  sin Inclination), y down.
- Shading, each step "over" the pixel's colour with its alpha (alpha' = α + A(1 − α/255), colour
  weighted accordingly), then the original alpha restored (this is where the old fit's
  a / (a + 0.2(1 − a)) dimming of semi-transparent pixels came from):
  1. Shadow Color at Darken/100 × (1 − profile value), 255 × that;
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

Open: the outside placement. Read from the same code, it measures distance over the clear
pixels, reads the profile with x = d/W, fades the mask over the last pixel and keeps the
composited alpha, but implementing that literally scored worse than the fit (bevel_probe_win
89.9-94.8% against 99.0%): the far field and the profile direction don't match yet, probably
because Fireworks hands the plug-in a larger image for an outside bevel. The fit below stays for
the outside placement.

### Fitted model (2026-11-16, now the outside placement only)


References: the grid's circle cells, then `crates/io/examples/bevel_probe.rs` rendered by
Fireworks MX on Windows (`probes/bevel_probe_win.png`, made by the user): a hard disc, a disc
with a soft halo, a soft alpha ramp with a soft hole, rings whose transparent pixels store white
or black, a square with a hole; × base, Smoothness 0/100, Width 5/30, outside.

- The object is its pixels at least half opaque. The profile's x runs from 0 at `width` inside
  it to 1 at its edge. Profile (`BEvl`, `Bevel: n/x y f/...`): f is Eye Candy's per-point corner
  flag, 1 sharp, 0 smooth. The curve is split at sharp points and each piece is the polynomial
  through its points (two: a straight line; three: the parabola), clamped to 0..1. Measured
  2026-11-16 on `crates/io/examples/rect_bevel_probe.rs` under Wine (tilt from the top edge's
  shading: within 0.5-1.2 degrees for 3-, 4- and 5-point smooth profiles, where Catmull-Rom and
  natural splines were 2-21 degrees off; a sharp middle point gives two straight pieces),
  eye2.png (the parabola) and the user's eye3_groove.png (7 points with sharp corners; its
  centre stays flat where the parabola would dip below 0).
- Height: the profile's drop over the bevel is width x (0.3 + Height Scale/100) (rect probe,
  straight profile: slopes 0.40, 0.55, 0.80 at Height 10, 25, 50; also the cones at Height 28,
  eye3 at 50, eye2 at 76), so Height 0 still bevels. Smoothness blurs it with sigma 5.25 x
  Smoothness/100 px, the same at every width.
- Distance to the edge (inside): measured to the anti-aliased edge line at the nearest outside
  pixel (normal from the Sobel gradient of alpha, offset from its coverage by Gustavson's EDTAA
  formula, perpendicular distance), where alpha has a real edge (gradient at least 1); soft ramps
  keep the plain distance. Distances to pixel centres stepped by up to 0.32 px around a 400 px
  circle and drew radial streaks on large domes (eye2.png); now within 0.07
  (`crates/io/examples/smooth_probe.rs`, eye2's bevel at Smoothness 0-100, under Wine: Fireworks
  MX shows faint streaks at Smoothness 0 and none from about 20).
- Flat areas are lit too: colour x sin(inclination) (196 -> 139 at 45 degrees); colour =
  mix(Shadow Color, object, n.L). Inclination is the light's elevation.
- Highlight: cos(angle(n, H))^e x Brightness, e = 13 + 78 (1 - Size)^0.56, H halfway between
  the light and the viewer. Fitted on `crates/io/examples/bevel_probe2.rs` (cones of constant
  slope, so every angle shows around them; colour without green, so green is the highlight) under
  Wine: exponents 85, 79, 66, 49, 13 at Highlight Size 10, 25, 50, 75, 100 (Size barely matters
  up to 50, then widens fast; eye3.png at Size 100 showed the earlier cone, Size% of 85.5 degrees,
  washing the whole dome out).
- **Inside**, every visible pixel is shaded, also the faint ones beyond the half-opaque edge,
  and keeps its alpha. A semi-transparent pixel's colour is scaled by a / (a + 0.2 (1 - a))
  before shading (measured along the light's perpendicular on `soft_bevel_probe`: 0.42 at alpha
  33, 0.80 at 112, 0.90 at 160, 0.97 at 224; the earlier alpha^0.4 was too dark in the middle).
  spectrum_wave.png (black, alpha 17..205 after Convert to Alpha) bevels along its alpha-128
  contour this way.
- **Outside**, the rim isn't the object's colour: the Shadow Color at alpha 1 - lit with the
  Highlight Color at alpha k over it, painted over the transparent pixels (black and white
  overlays). Transparent pixels' stored colour never matters (the white and black rings render
  identically).
- Colour math is f64 throughout, rounded once, in both colour-math modes (this is a fit, not a
  bit-exact port).
- Results (2026-11-16, after the profile, height and highlight measurements): eye.png 99.2%,
  eye2.png 98.5%, eye3.png 92.3%, eye3_groove.png 98.5%, ball.png 100%, plugin_test_windows.png
  91.4%, spectrum_wave.png 97.6%. Still off: eye3's very wide cone streaks a little more than
  Fireworks MX's, and spectrum_wave's highlight arc is broken where Fireworks MX's is smooth
  (alpha noise against the half-opaque edge; see below).

### Soft alpha and noise (open, 2026-11-16)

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

Marble is a first version from the test grid, not yet fitted.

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

## Motion Trail (fitted, 2026-11-16)

References: `crates/io/examples/trail_probe.rs` (a 60 px ringed disc and a disc with a 12 px soft
halo, one setting per cell) rendered by Fireworks MX on Windows (`probes/trail_probe_win.png`
next to the repo, made by the user), and SOLAR.png. Fireworks MX also runs Eye Candy under Wine
once `mfc42.dll` is in the prefix's `syswow64`; shape and alpha come out right there but blue is
lost (about value/20), also when the effects are re-applied from a script.

- The object's shape is its pixels at least half opaque. Copies of it are shifted k = 1..Length
  pixels along the direction, copy k squeezed across the direction by (1 − Taper/5000)^k about
  the object's centre line (the middle of its half-opaque pixels' extent across). Measured
  2026-12-07 on Wine renders of a 400 × 20 px bar trailing 274 px down: the trail's width per
  row follows the power within 0.002 for Taper 25, 50, 75 and 100, and doesn't depend on Length
  (40, 100, 274) or the object's size. Wide objects therefore trail in curves converging on their
  centre line, never quite to a point (helloLinesBG.png 90.3 → 97.7%, helloLines.png 91.0 →
  98.0%). The 2026-11-16 fit (linear, 1 − Taper·k/57.3, from 60–231 px discs over at most 108 px)
  stopped wide trails after 57 px.
- A trail pixel takes the nearest copy covering it: alpha Opacity × (1 - k/Length), linear over
  exactly Length whatever the Taper. A soft-edged object therefore trails at full strength from
  its half-opaque outline. The trail is then softened (Gaussian, sigma 1) and drawn behind the
  object.
- Colour (Smear Color from Edges): the object's pixel the copy maps to, averaged across the
  direction (Gaussian, sigma 2; fitted on SOLAR, the probe is indifferent).
- Smear Color from Edges off: not matched. Fireworks MX then draws the trail over the object
  too, with colours dragged across from the object's far side (the halo disc's red sector runs
  over yellow and green).
- Precise colour math: the trail stays in f64 through the softening and the compositing and is
  rounded once; the softening weights colour by alpha (Fireworks MX's own Gaussian, used in
  Classic, averages the colours of all pixels with any alpha alike). Same accuracy overall against
  the Windows render; at sharp colour borders on the trail's edge it is closer (411 of 575 pixels
  that differ by more than 4 levels between the modes).
- Softening, open: Fireworks MX's trail sides are perfectly sharp at Taper 0 (alpha 0 → 199 in
  one pixel), and with taper they soften as the trail goes on: about 1.7 px across the edge 11 px
  down the bar's trail, about 6 px at 100 px. FireCraft's sigma-1 Gaussian is too soft near the
  object and too sharp far along. Resampling each copy from the previous one (bilinear, one step
  along and one squeeze; whole-pixel shifts don't blur) reproduces the bar's edges closely but
  thins the converging trails near helloLinesBG's centre line (alpha 112 where MX has 135), also
  when the copies are painted far to near at their coverage; both lost 1–2 points on
  helloLinesBG, helloLines and SOLAR, so the Gaussian stays. Storing each copy in 8 bits (rounded
  down) eats the trail's inside, so MX keeps them more precisely.
- Speed: each pixel looks for its nearest covering copy only within the box the trail can reach,
  from the first copy that reaches back to the object's far side, stops once the copy's pixel is
  past the object's front or sides, and skips copies while the pixel is further from the shape
  (distance field) than it can move; rows run on several threads natively. helloLinesBG's trail
  takes ~125 ms, was 1.5 s.
- Accuracy: trail alpha on the probe within about 5 levels on average for the plain disc and 9-13
  for the halo disc (the halo's outer sides trail a little further in Fireworks MX); SOLAR.png 99.1%.
- SOLAR.png on Windows sometimes shows a green cast on first render; opening the effect and
  pressing Cancel re-renders it correctly (the user's observation). Check a reference for that
  before fitting colours to it.
