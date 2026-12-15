# Blend modes (Fireworks MX, measured)

Measured with a scripted Fireworks MX document: 6 base x 6 blend colours per mode, rendered and
saved by Fireworks (`setBlendMode`). The Tint formula and the luma weights were then pinned down exactly
(addresses for reference: the blend-function selector at `0x56d9c4` maps each mode value to a
function (Tint `0x56d6b0`, Luminosity `0x56d580`, Hue `0x56d270`, Color `0x56d480`, ...).

| Mode | `BLDi` | FireCraft formula | Max error vs Fireworks (0-255) |
|---|---|---|---|
| Normal | absent | source over; onto an opaque pixel `round((s*a + d*(255-a))/255)` | 0 (see below) |
| Multiply | 2 | b*s/255 | 0 |
| Difference | 3 | abs(b-s) | 0 |
| Screen | 5 | 255-(255-b)(255-s)/255 | 0 |
| Darken / Lighten | 9 / 10 | min / max | 0 |
| Hue | 11 | byte HSL: (h_s, l_b, s_b) | 0 |
| Saturation | 12 | integer HSV: (h_b, s_s, v_b); grey base unchanged | 0 |
| Color | 13 | integer HSV: (h_s, s_s, v_b) | 0 |
| Luminosity | 14 | integer HSV: (h_b, s_b, luma(s)) | 0 |
| Invert | 17 | 255-b | 0 |
| Erase | 25 | removes the base where the object is | 0 |
| Tint | 29 | b + (s-b)*(255-luma(b))/255, integer, /255 rounding as Fireworks | 0 |

`luma(c) = (109 R + 366 G + 37 B) >> 9`: Rec. 709 weights 0.2125/0.7154/0.0721 scaled by 512,
computed once at startup in Fireworks.

Mode value 4 has a blend function in Fireworks MX (`0x56cc80`) but no menu entry.

All modes are bit-exact on the measured grid. Fireworks has two colour models, both ported in
`crates/raster/src/fwhsl.rs`:

- **Byte HSL** (`0x564e70` RGB->HSL, `0x565110` back): floating point, channels scaled by the
  constant 1/255 (a multiply, which matters for truncation), every component truncated to a byte;
  hue byte = degrees/360*255. Used by the Hue mode and the Hue/Saturation effect.
- **Integer HSV** (`0x565490`, `0x565590`): all integer, C division; hue in sextants of 42/43
  (0, 85, 170 for red, green, blue). Used by Saturation, Color and Luminosity.

Partial opacity is a linear mix between the base and the blended colour (measured at 25/50/75%).

## High-precision colour math (FireCraft option)

Document Property inspector > Color math (default for new documents in Preferences): *High precision*
or *Classic* (Fireworks MX's exact results; files from Fireworks open with it). High precision keeps the same colour models and parameters but computes in `f64` and rounds once
(`crates/raster/src/colormath.rs`): no ~1.4 degree hue steps, no byte truncation of saturation and
lightness, float luma and Tint. Images between steps stay 8 bits per channel. Saved as `FCMi`
(see fireworks-png.md); Fireworks MX renders such files with its own math.

**Measured compositing** (`crates/io/examples/composite_probe.rs` through tools/fwmx-oracle,
canvas (100, 150, 200), all exact): a bitmap's alpha ramp over the canvas (256/256), the same at
50% object opacity (256/256), solid paths at 1..100% (100/100), a bitmap over a semi-transparent
one (256/256). Rules: opacity byte `b = round(percent * 255 / 100)`; alpha `round(a * b / 255)`;
onto an opaque pixel `round((s*a + d*(255-a))/255)`.

**Normal onto opaque pixels rounds** (2026-11-05): semi-transparent texture-fill pixels over
white match Fireworks MX only with `round((s*a + d*(255-a))/255)` (21,600 pixels); FireCraft
truncated before. It raised parity on gym.png and spectrum_wave.png by ~7 points each (pixels
within 2 levels) but lowered ball.png, sun.png and tm.png by 0.3-1.3: effect-heavy files, which
suggested that Fireworks truncates when compositing effect results.

Resolved since (parity run of 2026-12-11, e5bb653): the effects themselves were measured
([effects.md](effects.md): Glow's byte opacity and truncated product, the truncating softness
filter of shadows and glows, Bevel Boss), and with compositing still rounding, ball, sun and gym
match 100% and spectrum_wave 99.99%. The truncation was inside the effects, not in compositing
their result. tm.png (93.0%, unchanged since at least 2026-12-07) differs in its elevator's blur
and along the arrows' edges, not in rounding. No oracle probe has tested effect compositing
directly; the parity results make truncation there very unlikely.

## Fireworks CS6 differs (measured 2026-11-14)

CS6 keeps the blend mode of MX files (it reads `color` etc. and saves it back) but renders Hue,
Saturation, Color and Luminosity with the Photoshop/W3C non-separable formulas instead of MX's
HSL/HSV: Rec. 601 `Lum = 0.3 R + 0.59 G + 0.11 B`, `SetLum` + `ClipColor`, `SetSat`. Probe: four
bases (white, grey 128, peach (255,208,176), navy (32,64,128)) under an orange (224,96,16) rectangle,
`tools/fwcs6-oracle`; CS6 matches those formulas within 2 levels:

| Base | MX/FireCraft Color (HSV, approx.) | CS6 Color |
|---|---|---|
| (255,255,255) | (255,109,18) | (255,255,255) |
| (128,128,128) | (128,55,9) | (226,98,18) |
| (255,208,176) | (255,109,18) | (255,209,180) |

A white base under Color stays white in CS6 but takes the colour in MX, so circles_hi.png (a
Color-blended gradient over light circles) looks washed out in CS6. Nothing in the file selects
the math: CS6 applies its own to MX files. FireCraft keeps the MX math; CS6-made files using these
four modes therefore look different in FireCraft. The separable modes weren't compared.
