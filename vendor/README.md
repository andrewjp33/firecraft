# Vendored crates

Unmodified copies of crates.io releases except where listed. The workspace `Cargo.toml` uses them
through `[patch.crates-io]`. Each folder keeps its own licence files.

## jxl-oxide 0.12.6 and jxl-jbr 0.2.1

- Source: https://github.com/tirr-c/jxl-oxide (`jxl-oxide` at commit 74c45ba, `jxl-jbr` at
  f37ac03; see each `.cargo_vcs_info.json`)
- Licence: MIT OR Apache-2.0
- Change: `Cargo.toml` requires `brotli-decompressor` 6.3.1 instead of 5.0.0. Nothing else.

Why: `brotli-decompressor` before 6.2.0 has the block-switch bug of CVE-2026-111497
("Broccoli2Shell"), and there is no fixed 5.x. JPEG XL files reach it when FireCraft opens them:
Brotli-compressed metadata boxes (`brob`) and JPEG reconstruction data (`jbrd`) are decompressed
while the file is read. Both crates use only `DecompressorWriter` (`new`, `write_all`, `flush`,
`close`, `get_ref`, `into_inner`), which 6.x keeps unchanged. Tests: the JPEG XL tests in
`crates/io/src/formats.rs`.

To check the copies: `diff -r` against `~/.cargo/registry/src/*/jxl-oxide-0.12.6` (and
`jxl-jbr-0.2.1`) shows only that line.

Remove both folders and the `[patch.crates-io]` entries once a jxl-oxide release requires
brotli-decompressor 6.2 or later.

## zopfli 0.8.4

- Source: https://github.com/zopfli-rs/zopfli (see `.cargo_vcs_info.json`)
- Licence: Apache-2.0
- Change: the same output 2 to 4 times faster, most in pictures with large even areas. A 2880 x 1704 one took the
  PNG optimizer's level 7 52 s instead of 171 s on 12 threads; photo-like ones gain 2 to 2.7 times (optimized
  builds, 2027-01-02).
  - `matches.rs` (instead of `cache.rs`) keeps all matches of a block. The cache held eight for each position;
    where there are more, they were searched again in each of the 15 runs. The blocks get theirs out of the
    search that finds where to split: only what touches a block's end is searched again.
  - `squeeze.rs`: what a match costs comes from a table made once per run, and eight lengths are compared at a
    time, with AVX2 where the processor has it (`best_lengths`, the one added `unsafe`).
  - `lz77.rs` compares four bytes before a whole match, and `hash.rs` keeps the chains apart from the hash values.

The output must stay the same, byte for byte: `crates/io/tests/zopfli.rs` has checksums made with the original.
Compared as well when it was made: 3000 generated inputs, with and without AVX2, and 119 pictures.

To check the copy: `diff -r` against `~/.cargo/registry/src/*/zopfli-0.8.4` shows these files only. When
`oxipng` requires a newer zopfli, Cargo warns that the patch is unused: see first whether it is as fast by itself.
