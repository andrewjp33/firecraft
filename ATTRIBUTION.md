# Attribution

FireCraft is MIT OR Apache-2.0. It adapts small pieces from these projects under their licences:

## FirePixel

- Project: https://github.com/Zignixx/firepixel
- Licence: Apache License 2.0
- Copyright: the FirePixel authors

Adapted:

- `crates/ui-egui/src/fpui/`: FirePixel's re-creation of Fireworks CS's colour pop-up
  (`color_picker.rs`, from `crates/fp-ui/src/inspector/color_picker.rs`), its glyph set
  (`glyphs.rs`, from `inspector/glyphs.rs`), field/button helpers (`fields.rs`, from
  `inspector/fields.rs`, `widgets.rs`, `dialogs/mod.rs`), its default theme colours (`theme.rs`)
  and English texts (`texts.rs`, from `fp-i18n`'s en locale). FireCraft's changes are listed at
  the top of `color_picker.rs`.
- `crates/engine/src/paint.rs`: how a painted stroke is composed and the Eraser's dab spacing,
  from FirePixel's `crates/fp-engine/src/paint.rs` and `commands/bitmap.rs`. The Eraser's tip was
  measured against Fireworks MX (`docs/behavior/painting.md`).
- `crates/raster/src/path.rs` (`fill_polygons_feathered`): Fireworks' feathered fill edge as
  reconstructed in FirePixel's `crates/fp-vector/src/feather.rs`.
- `crates/raster/src/effects.rs` (`tent_plane`, shadow and glow softness): the triangle filter and
  truncating shadow offset as measured in FirePixel's `fp-raster/src/mask.rs` and `fp-effects/src/shadow.rs`.
- `crates/raster/src/bevel.rs` (AngleSoftness): direction averaging and map softening as measured in
  FirePixel's `fp-effects/src/bevel.rs`.
- `crates/doc/src/auto_shape.rs`: the Auto Shapes' geometry started from FirePixel's
  `crates/fp-script/src/autoshape/shapes`, checked and corrected against Fireworks CS6.
- `crates/io/src/export/bmp.rs`: the constant in a BMP's resolution, as found in FirePixel's
  `fp-export/src/formats.rs`.
- `crates/io/src/avif`: reading AVIF files (the container, and the colors from what the decoder
  returns), from FirePixel's `crates/fp-io/src/isobmff.rs` and `avif_in.rs`; FireCraft added
  conversion to sRGB.
- `crates/text`: fonts, layout and rasterising, adapted from FirePixel's `fp-text` crate.
- `crates/doc/src/pathops`: boolean operations on Bezier paths (union, intersection, difference),
  from FirePixel's `crates/fp-vector/src/pathops/boolean.rs` and `geom.rs` and `CubicBez` from
  `crates/fp-geom/src/bezier.rs` (v0.2.24), comments translated to English.
- `crates/doc/src/brush_presets.rs`: Fireworks' stroke presets with their brush settings, from
  FirePixel's `fp-engine/src/commands/panel.rs` (`BRUSH_PRESETS`) and the English names from its
  `fp-i18n` en locale (FireCraft added the sensitivities it lacked, read back from Fireworks MX).
- `crates/raster/src/pattern.rs`: how Pattern and Web Dither fills map to pixels, as measured in
  FirePixel's `crates/fp-vector/src/paint.rs`.
- `crates/raster/src/effects.rs` (`gaussian_blur`): Fireworks' Gaussian blur as reconstructed in
  FirePixel's `crates/fp-raster/src/filters/gauss.rs` (kernel in single precision, separable
  passes rounding down to 8 bits, colour over non-transparent pixels, output margin).
- `crates/raster/src/filters.rs`: Fireworks' classic filters as reconstructed in FirePixel's
  `crates/fp-raster/src/filters/convolve.rs` (3x3 filters), `table.rs` (Levels, Auto Levels, Curves
  with its curve flattening) and `gauss.rs` (Unsharp Mask), checked against Fireworks MX
  (`docs/behavior/effects.md`). `crates/ui-egui/src/tables_ui.rs`: the Curves point-editing rules from
  FirePixel's `crates/fp-ui/src/dialogs/curves.rs`.
- `crates/stroke` (`firecraft-stroke`): FirePixel's stroke engine, from `crates/fp-vector/src`
  (`attrs.rs`, `brush.rs`, `coverage.rs`, `natural.rs`, `stroke.rs`, and `mul` from `paint.rs`) and
  `crates/fp-geom/src/flatten.rs` (FirePixel v0.2.23), with the items they used from `fp-geom`,
  `fp-color` and `fp-raster` copied into `support.rs` (`Mask`, `RgbaImage` and the contour types
  reduced). FireCraft's changes: imports, rows rasterized sequentially instead of with rayon,
  the older chord flattening and fill painting left out. Licensed Apache-2.0 like the original.

- `crates/raster/src/nine.rs`: the per-axis 9-slice mapping rule (`AxisMap::new`/`apply`, guide
  rounding, zero margin for guides outside the box, fallback to plain scaling) from
  `crates/fp-render/src/nine.rs`. FireCraft added the inverse mapping and bitmap resampling.
- `docs/fireworks-png.md`: the names of CS-era 9-slice nodes (`NGSv` with `NGLb`, `NGKi`, four
  `NGCf` guides, `NGMv`, `NGVv`) follow FirePixel's reader (`crates/fp-fwpng/src/read.rs`).

## Ubuntu font

- `crates/ui-egui/fonts/Ubuntu-Regular.ttf`: the interface's font, Ubuntu Regular 0.83
  (https://github.com/google/fonts/tree/main/ufl/ubuntu), unchanged.
- Licence: Ubuntu Font Licence 1.0 (`crates/ui-egui/fonts/UFL.txt`)
- Copyright: 2010-2011 Canonical Ltd.

## Noto Sans JP, KR and SC

- Offered for download by the web version, for Japanese, Korean and Chinese in documents; not in
  this repository. `apps/firecraft-web/fetch_fonts.py` gets them from Google Fonts
  (https://github.com/google/fonts/tree/main/ofl, notosansjp, notosanskr and notosanssc) for the web
  build, unchanged but compressed.
- Licence: SIL Open Font License 1.1 (on the site as `fonts/NotoSans-OFL.txt`)
- Copyright: 2014-2021 Adobe (http://www.adobe.com/), with Reserved Font Name "Source"

## Interface translations

- `i18n/<locale>.tsv`: FireCraft's interface catalogs (German, Spanish, French, Italian, Japanese,
  Brazilian Portuguese, Russian, Turkish), read with the Craft apps' `craft-i18n` crate
  (storytold/craft-libs) in the catalog format of storytold/craft-i18n. Clean room: written from
  the plain meaning of the
  English; no other product's localisation, string table or translated interface was consulted
  or copied.
- The rows under "Shared with the other Craft apps" are taken from storytold/craft-i18n
  (`locales/<locale>/common.tsv` at commit 623fee1, MIT OR Apache-2.0; Japanese at commit
  f8a564f, Brazilian Portuguese at commit f0b12de); a few of them were reworded for
  FireCraft's terms.
- FireCraft's own rows were drafted with AI assistance (Claude) on 2026-12-13 and have not yet
  been reviewed by native speakers. The Japanese ones were contributed by motoisan: drafted with
  AI assistance (Muse) on 2026-12-18 and reviewed by a native speaker. The Brazilian Portuguese
  ones were drafted with AI assistance (Claude) on 2026-12-26 and have not been reviewed yet. Rows
  added later, in every language including Japanese (from 2026-12-19, mostly the web version's
  font dialogs), were
  drafted with AI assistance (Claude) and have not been reviewed yet. Corrections are welcome.

## Third-party libraries

FireCraft's dependencies keep their own licences (see `Cargo.lock`). Binary releases must carry
their notices; among them:

- `jpeg-encoder` (JPEG export): MIT or Apache-2.0, and the IJG licence: "This software is based in
  part on the work of the Independent JPEG Group."
- libwebp (WebP export, via the `webp` crate): BSD-3-Clause.
- `jixel` (JPEG XL export): BSD-3-Clause or Apache-2.0. `jxl-oxide` (JPEG XL import): MIT or
  Apache-2.0; it and its `jxl-jbr` are vendored in `vendor/` with one dependency version changed
  (`vendor/README.md`). Their Brotli decoder, `brotli-decompressor`: BSD-3-Clause or MIT.
- `ravif` and `avif-serialize` (AVIF export): BSD-3-Clause, with the encoder `rav1e` (BSD-2-Clause).
  `sqzer-rav1d` (AVIF import; the Rust port of dav1d): BSD-2-Clause.
- `oxipng` (PNG optimizer): MIT, with libdeflate (MIT) and `zopfli` (Apache-2.0), vendored
  in `vendor/` and made faster (`vendor/README.md`).
- `egui_system_font_provider` and `fontique` (finding installed fonts): MIT or Apache-2.0, with
  `yeslogic-fontconfig-sys` (MIT) on Linux.

