# Bevel and Emboss (Fireworks MX)

`EffectMoaID` `{7fe61102-6ce2-11d1-8c76000502701850}`, `BevelType` 0 Inner Bevel, 1 Outer Bevel,
2 Raised Emboss, 3 Inset Emboss (4 is the Glow, see effects.md). Implemented in
`crates/raster/src/bevel.rs`.

Sources: Fireworks MX's routines (addresses for reference: edge-shape function `0x5dcad0`, lighting `0x5dcbc0`,
integer atan2 `0x5649f0` with its table at `0xe83f64`/`0xe83fa4`, distance-vector passes
`0x5d9260`/`0x5d9d10`/`0x5d9f90`, driver `0x5de1a0`), then fitted and checked against Fireworks
renders of 60x60 squares (`tools/fwmx-oracle`, grids of every type, edge shape, button state,
light angle, colour and softness).

## Algorithm

1. **Band.** Inner: the object's pixels (alpha > 0) within `width` of the nearest pixel outside it
   (`d` = 1 for the edge pixel). Outer/Emboss: the pixels that aren't fully opaque (alpha < 255),
   within width of the nearest opaque one, so the object's anti-aliased rim is part of the band.
   All are anti-aliased at their far end: coverage = clamp(width + 1 - d, 0, 1).
2. **Offset to the edge** (`0x5d9d10`, `0x5d9990`). Spread from the edge ring by ring (a ring is
   one whole pixel of distance), each in reading order. A pixel looks at the neighbors reached
   before it, clockwise from the upper left, and takes the shortest of their offsets plus the step
   to them; the first wins a tie. If exactly two are as near and at most 90 degrees apart (|sum| >=
   sqrt(2) d), it takes the direction of their sum at the same length, rounded to whole pixels. So
   along a staircase the outcome hangs on the order: below left of an object the pixels between two
   steps face between them, above left the step in the same row wins.
   The **normal** is the direction out of the object along that offset: Fireworks' integer atan2 in
   whole degrees 0..359 (y down), put on a byte (`degrees * 255 / 359`, rounded down) of 256 to the
   circle. That turns straight edges by over a degree (the top edge acts like -91.4 degrees).
3. **Edge shape** `s` at `t = d / width` (Outer: `1 - d / width`):

   | SlopeType | Name | profile(t) |
   |---|---|---|
   | 0 | Flat | 1 |
   | 1 | Smooth | 1 - t |
   | 2 | Sloped | t |
   | 3 | Frame 1 | 1 if t <= 0.65, else -1 |
   | 4 | Frame 2 | 1 if t <= 0.4; 0 if t <= 0.7; else -1 |
   | 5 | Ring | cos(pi t) |
   | 6 | Ruffle | cos(3 pi t), negated for 1/3 < t < 2/3 |

   `s = profile(t) * SlopeMultiplier`; if |s| > 1 then `s = 1/s` (so a multiplier of 2 halves a
   Flat bevel). Embosses ignore the edge shape (`s = 1`). Inset Emboss and button states Down /
   Over While Down negate `s`.
4. **Lighting.** `a = LightAngle + normal` (minus 180 if s < 0), wrapped to (-180, 180]:
   - highlight = round(255 * max(0, 1 - |a|/90))
   - shadow = round(255 * max(0, |a|/120 - 1/2)); Embosses: round(255 * max(0, |a|/90 - 1))
   - each multiplied by |s| * BevelContrast/100 and truncated. Highlight and shadow overlap for
     60 < |a| < 90.
5. **Compositing.** Inner: ShadowColor then HiliteColor over the object's band pixels. Outer:
   the same over a band of OuterBevelColor. Both go over the pixel as it is, translucent or not,
   and its alpha is put back afterwards, so translucent pixels take more of the shading. Emboss:
   the shading alone. In Outer and Emboss the object then goes on top (it shows at its anti-aliased
   rim); an Emboss without ShowObject takes out what the object covers and shows EmbossFaceColor
   (default transparent) there.
6. **Button states** (`ButtonState`): 1 Over = HitBlendColor (`#ffffff3f`) over the result,
   2 Down = DownBlendColor (`#0000003f`), 3 Over While Down = HitBlendColor; 2 and 3 also invert.
7. **AngleSoftness** (capped at 10; `0x5d9f90`) replaces every pixel's normal by the direction of a
   sum over the band pixels within that radius `r`, so a stair-stepped edge reads as a straight one.
   Pixels whose normal is over 90 degrees away are left out. The offsets of step 2 go in at their
   full length, times `r + 1 - |max(dx, dy)|`, with `dx`, `dy` the place in the window: not the
   same all round, so the result leans a little to one side. Inner and Outer Bevel then soften the
   highlight and shadow maps with a triangle filter of half that radius.

## Accuracy

Measured on an oval, a rectangle turned 20 degrees, and an oval turned 35 degrees, all kinds, widths
2-10, softness 0, 3 and 8 (`probes/bevel_curves_mx`, 2026-12-24): within 8 levels everywhere, embosses
within 2, but for a few pixels with almost no alpha. Round a single pixel the normals are exact in
every direction, with softness and without. Earlier grids of squares cover the edge shapes, buttons,
colors, contrast, and light angles.

`EdgeThreshold`, `MaskSoftness`, `LightDistance` are not used yet (no visible effect found for the
last two; Fireworks saves an `EdgeThreshold` of 0 with its bevels).
