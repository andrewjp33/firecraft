# Blend modes (Fireworks MX and CS6, measured)

FireCraft has Fireworks CS6's modes, in its list's order, and Fireworks MX's version of the five
modes CS changed as "(classic)" ones ([below](#two-versions-of-five-modes)).

## Fireworks MX's modes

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
| Hue (classic) | 11 | byte HSL: (h_s, l_b, s_b) | 0 |
| Saturation (classic) | 12 | integer HSV: (h_b, s_s, v_b); grey base unchanged | 0 |
| Color (classic) | 13 | integer HSV: (h_s, s_s, v_b) | 0 |
| Luminosity (classic) | 14 | integer HSV: (h_b, s_b, luma(s)) | 0 |
| Invert | 17 | 255-b, as strongly as the base is there (source alpha x base alpha): nothing over transparency | 0 |
| Erase | 25 | removes the base where the object is | 0 |
| Tint | 29 | b + (s-b)*(255-luma(b))/255, integer, /255 rounding as Fireworks | 0 |

`luma(c) = (109 R + 366 G + 37 B) >> 9`: Rec. 709 weights 0.2125/0.7154/0.0721 scaled by 512,
computed once at startup in Fireworks.

Mode value 4 has a blend function in Fireworks MX (`0x56cc80`) but no menu entry. Scripts call it
`overlay`, but it isn't CS6's Overlay: it draws `b + (1 - 2b) * s(1 - s)` (values 0..1). FireCraft
always draws value 4 as CS6's.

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

**Onto semi-transparent pixels** (2026-12-24, MX and CS6 alike), in bytes, for every mode; `r(x)` is
`x/255` rounded, `/` cuts to whole numbers:

    sa    = r(top alpha * opacity)
    alpha = sa + ba - r(sa * ba)                 ba: the base's alpha
    share = 255 * sa / alpha                     cut, not rounded
    src   = r(s * (255 - ba) + B(b, s) * ba)     Normal: s
    color = r(b * (255 - share) + src * share)

Solved from Color Fill at 1..100% on alpha 5..255: exactly this share in all 5,200 cases, every pixel
exact. Objects over each other: 24,576 pixels per mode, 99.8-100% exact, the rest off by 1 (ties at
128/255 that go either way; not understood). FireCraft cut several steps before (`Rgba::over`): 45%
exact with Normal, up to 33 levels off on faint pixels. In the parity run 28 Fireworks files came closer
(tubes.png's mean error from 0.075 to 0.005); Buttons, folds5 and folds7 lost up to 0.02%, not
looked into. Invert draws `255 - b` at `r(top alpha * ba)`. MX's Normal has no
such ties: exact on every pixel. High precision color math does the same
in `f64`, rounded once.

## Two versions of five modes

Fireworks CS changed what Hue, Saturation, Color and Luminosity do and kept their numbers (`BLDi`
11-14). CS6 draws them with the luminosity model of the W3C formulas, MX with HSL/HSV: a white base
under Color stays white in CS6 and takes the color in MX (circles_hi.png looks washed out in CS6).
Each program applies its own to every file.

**Tint** (29) is the same on opaque pixels (CS6 differs by 1 in 0.2%), but over a semi-transparent base
MX draws the tinted color as it is (`src = B(b, s)` in the formula above), where CS6 lets the blend
color show as with the other modes. Measured on 24,576 pixels, every one exact for MX. Color Fill draws
Tint MX's way in both, so it has only one there.

FireCraft has both: **Color** is CS6's, **Color (classic)** below it is MX's, and so on.

* A file from Fireworks MX opens with the classic ones, a file from CS (`VRSi` in the root) with
  CS's. Files FireCraft saved before it had both have no mark, so they open as they looked.
* Saving writes the same number for both. Where the file's own Fireworks would draw the other
  version, FireCraft adds a mark for itself (`FCBi`, [fireworks-png.md](../fireworks-png.md)).
* So Fireworks MX shows either version as MX's, CS6 either as CS6's. A file re-saved by one of them
  loses the marks and opens in FireCraft as that program shows it.
* Color Fill has the same two versions (`Blendmode`, marked by a `firecraft_blend` key), and two of
  **Erase**: MX's fills as Normal, CS6's more weakly at partial opacity ([effects.md](effects.md)).
  "Erase (classic)" isn't in its list, being the same as Normal, but a file from MX shows it. As an
  object's blend mode Erase is the same in both.

## Fireworks CS6's modes

Measured 2026-12-24 in Fireworks CS6 (`crates/io/examples/blend_mode_probe.rs`, files in
`probes/cs6_blend`): all 65,536 gray pairs, 32,768 random color pairs and 24,576
semi-transparent pixels per mode. Names and order are those of its Layers panel. `b` base, `s` blend color, 0..255;
`/` cuts to whole numbers, results are clamped; a zero divisor gives full.

| Mode | `BLDi` | Formula |
|---|---|---|
| Average | 30 | (b+s)/2 |
| Dissolve | 7 | see below |
| Color Burn / Inverse Color Burn | 37 / 39 | 255 - 256(255-b)/s / the same with b and s swapped |
| Soft Burn | 41 | Soft Dodge with b and s swapped |
| Linear Burn | 8 | b+s-255 |
| Color Dodge / Inverse Color Dodge | 36 / 38 | 256b/(255-s) / swapped |
| Soft Dodge | 40 | b+s < 256: 128b/(255-s), else 255 - 128(255-s)/b |
| Linear Dodge, Additive | 18, 46 | b+s |
| Overlay | 4 | b < 128: 2·round(bs/255), else 255 - 2·round((255-b)(255-s)/255) |
| Soft Light | 34 | 0..1, s < 0.5: 2bs + b²(1-2s), else 2b(1-s) + sqrt(b)(2s-1) |
| Fuzzy Light | 35 | 0..1: 2bs + b²(1-2s) for every s |
| Hard Light | 33 | s < 128: bs/128, else 255 - (255-b)(255-s)/128 |
| Vivid Light | 19 | s < 128: Color Burn with 2s, s > 128: Color Dodge with 2s-255, s = 128: 128 |
| Linear Light | 20 | b+2s-255 |
| Pin Light | 21 | s < 128: min(b, 2s), else max(b, 2s-256) |
| Hard Mix | 22 | b+s < 255: 0, else 255 |
| Exclusion | 32 | b+s - bs/128 |
| Negation | 31 | 255 - abs(255-b-s) |
| Hue, Saturation, Color, Luminosity | 11-14 | W3C non-separable, see below |
| Red, Green, Blue | 51, 52, 53 | that channel from s, the others from b |
| Reflect / Glow | 42 / 43 | b²/(255-s) / swapped |
| Freeze / Heat | 44 / 45 | 255 - (255-b)²/s / swapped |
| Subtractive | 47 | b+s-256 |
| Subtract | 54 | b-s (new in CS6; not in CS5) |
| Interpolation | 48 | round(64-64cos(πb/255)) + round(64-64cos(πs/255)) |
| Stamp | 49 | b+2s-256 |
| XOR | 50 | b xor s |

MX's modes CS kept (Multiply, Screen, Darken, Lighten, Difference, Invert, Tint, Erase) give the
same opaque pixels in both (Tint within 1 in 0.2%).

* **Hue, Saturation, Color, Luminosity**: `Lum = (4915 R + 9667 G + 1802 B + 8192) >> 14` (0.30, 0.59,
  0.11), `SetSat`, `SetLum` and the clipping of the W3C formulas; each division rounds by adding a
  half and cutting towards zero, so a channel clipped to black ends at 1, not 0.
* **Match**: every opaque pair exact, but for Fuzzy Light (0.2%) and the four above (0.05%), which
  differ by 1. Over and under semi-transparent pixels, 0.03-0.2% differ, by 1 (see "Onto
  semi-transparent pixels" above). Invert and Erase are exact everywhere.
* **Dissolve** shows a pixel by chance, as often as alpha x opacity says, and draws the ones that
  show as Normal with their own alpha. CS6 draws lots again at every redraw; FireCraft's pattern
  belongs to the place on the canvas, so it holds still and every save is the same.
* **High precision** color math uses the same formulas in `f64`, rounded once, without the shortcuts
  (256 for 255, Vivid Light's 128, the clipped 1).
* Fireworks MX draws a mode it doesn't have as Normal, and keeps its number when it saves.
