# Magic Wand (Fireworks MX behaviour, measured)

All numbers below were measured by driving Fireworks MX (build shipped with Fireworks MX, run under
Wine 9 on Linux) with `tools/fwmx-oracle/wand_edge.sh`: open a test PNG, pick the Magic Wand with
settings written into the preferences file, click, press Delete, save, then read back the alpha
channel. They are encoded as unit tests in `crates/raster/src/wand.rs`.

## Settings

The Property inspector shows **Tolerance** (0-255), **Edge** (Hard Edge / Anti-alias / Feather) and
a number box that is the **feather amount**; it is only enabled when Edge is Feather (grayed and 0
otherwise, by design, also in the shipped help: *Using Fireworks MX > Bitmap selection tool
options*). The preferences file stores `WandToolTolerance`, `WandToolAntiAliased` and
`WandToolFeatherAmount`; the edge mode is derived as *feather > 0 → Feather, else anti-aliased →
Anti-alias, else Hard*. Scripts reach the same code through
`dom.selectSimilarFromPoint(p1, tolerance, edgemode, feather, combineMode)` with edge modes
`"hard edge"`, `"antialias"`, `"feather"` and combine modes `"replace"`, `"add"`, `"subtract"`,
`"intersect"`.

## Measured algorithm

1. **Distance** from the clicked (seed) colour, per pixel:
   `d = max(0, max(ΔR, ΔG, ΔB)) + max(0, −min(ΔR, ΔG, ΔB))`
   (largest channel increase plus largest channel decrease). Verified on 18 colour offsets, e.g.
   Δ = (+30,+30,+30) → 30, (0,+60,−20) → 80, (0,−60,+60) → 120.
2. **Region**: pixels 4-connected to the seed with `d ≤ tolerance`.
3. **Hard**: region selected at 255.
4. **Anti-alias**: additionally, every pixel *outside* the region that is 4-adjacent to it (a
   one-pixel ring; diagonal neighbours are not included) is selected at
   `clamp(255 + tolerance − d, 0, 255)`.
5. **Feather**: anti-alias mask, then feathered by the amount.

Delete then scales each pixel's alpha by `1 − selection/255`; fully removed pixels become
`ARGB 00FFFFFF`.

| Test (100×100 white with a hard red disc, r = 30) | Tolerance | Edge pixels (alpha after Delete) |
|---|---|---|
| Anti-alias | 0 | none: identical to Hard |
| Anti-alias | 10 | 172 px at alpha 245 |
| Anti-alias | 32 | 172 px at alpha 223 |
| Anti-alias | 102 | 172 px at alpha 153 |
| Hard | 102 | none |

On a soft-edged (anti-aliased) disc the ring follows the same formula (e.g. tolerance 32, ring pixel
`(255, 131, 131)` → selected 156).

## Consequence: "Anti-alias does nothing"

On hard-edged artwork (screenshots, pixel art, flat colours) `d` across the edge is large, so the
edge strength is simply the tolerance. Low tolerances therefore give an invisible edge (0 gives
none at all), and the effect only becomes visible around tolerance ~100, where the region starts to
swallow neighbouring colours. This is Fireworks MX's design, not an incompatibility with modern
computers; it matches user reports that the setting is "very picky".

## FireCraft

* `AntiAliasStyle::Classic` reproduces the above exactly.
* `AntiAliasStyle::Smooth` (default) keeps the same region but computes the ring's coverage from the
  image: each ring pixel is *unmixed* between the seed colour and the colour beyond the edge
  (least squares over RGB), which recovers the true partial coverage of anti-aliased artwork, and
  hard staircase edges get geometric smoothing (the share of the pixel's 3×3 block inside the
  region). Tolerance then only decides membership; the edge is visible at every tolerance.

* The bitmap counts as covering the canvas, transparent beyond its own pixels, as Fireworks MX
  works on it (a marquee reaches past it too): a click on its transparent part selects around
  its picture out to the canvas's edges, not to the bitmap's. (Reported by the user from MX,
  2026-12-21; until then FireCraft stopped at the bitmap's bounds.)

## Close gaps

FireCraft's own (the user's request, 2026-12-31): outlines that don't quite meet let the selection run out
between them. **Close gaps** in the Properties panel (0 to 999 pixels, at first 0: off) counts openings up to
that width as closed. Fireworks has nothing like it: there it took Contract Marquee, the Lasso and Expand
Marquee.

* The selection is cut off where the opening is **narrowest**, straight across, and reaches into every
  corner of the shape. A larger number than needed gives the same.
* The number changed after the click redoes the selection (Live marquee): drag it up until the
  selection no longer runs out.
* A shape that only narrows somewhere **stays whole**: within it, a part is cut off only where the way to it is
  no wider than the gap and at most half as wide as the part. A second click with Shift adds one. (At first
  any part wider than the gap was; a corner as wide as the number came and went with each pixel of it.
  Reported by the user, 2026-12-31.)
* From the outside, a shape is told by being a fifth wider than its opening, and at least 5 pixels wide.
* What lies beyond the canvas's edges is outside, so an opening close to an edge is cut off at the opening
  and not up to the edge. A shape that the edges cut off reaches them.
* Measured between pixel centers, so an opening of an even width is closed by a number one smaller too.
* The Paint Bucket and Content-Aware Fill don't have it.

`crates/raster/src/gaps.rs`: each pixel's distance to the edge of the similar colors gives rooms, which are
joined unless they are that much wider than the way between them, and the rest goes to the rooms by the
widest way (a watershed). About 20 ms for 500 x 500 pixels
and 1 s for 3000 x 3000 (`wand_gaps`, which also draws the results).

## Use Entire Document

FireCraft's own for the wand (2026-12-31), named and meant as the Rubber Stamp's: it selects by the picture as
it's seen, all visible objects of the frame and the canvas color, instead of by one bitmap. Off at first.
With Close gaps, the area between several paths can be selected without a flattened copy of them, and
Convert Marquee to Path makes a path of it.

* The selection applies to the bitmap it would without the option: the one with the marquee, the selected
  one, or the one clicked. Where there is none (a path, or empty canvas) it applies to none, as a
  marquee there: filling or painting in it makes a new bitmap.
* Hidden objects and layers don't count. Only the canvas is looked at, not what lies beyond it.
* Ticking it after the click redoes the selection (Live marquee), as the other settings do.

Unknowns: how alpha in the source participates in the distance (all tests used opaque images), and
the region's connectivity for diagonal-only paths (assumed 4-connected like the ring).
