# Vendored crates

## vectorcraft-trace, vectorcraft-geom

From [VectorCraft](https://github.com/storytold/vectorcraft) (the ArtCraft
team), commit `a3b93d585b3458c9296776a32fe6924c748ec3f7` (2026-11-29),
dual-licensed MIT OR Apache-2.0 (license files in each folder).

- `vectorcraft-trace`: Image Trace, used by `src/trace.rs` to turn PNG/JPEG
  logos into stitchable shapes.
- `vectorcraft-geom`: its geometry types.

What differs from upstream:

- The manifests: concrete versions instead of workspace inheritance.
- `vectorcraft-trace/src/raster.rs` decodes and encodes with the `image`
  crate, as ZigZag does everywhere else. Upstream moved to its own
  `craft-image-codecs` (a git dependency on `storytold/craft-libs`, which
  brings in several more decoders). The size limits, the first-frame GIF
  check and the box-filtered downscale there are upstream's; only the
  three functions that call a decoder (`decode`, `decode_to_fit`,
  `encode_png`) and the header probe are ours.
- `vectorcraft-trace/src/opaque.rs` (the outline of an image's opaque
  area; ZigZag doesn't call it, and it needs that codec crate) is left
  out, with its four tests in `src/tests.rs`.
- The trace image-quality harness (`tests/quality`) and the geom property
  tests (`tests/prop_geom.rs`) are left out.

To update: copy `crates/trace/src`, `crates/trace/tests/*.rs` and
`crates/geom/src` from a newer commit, put the three things above back,
and update the hash. Upstream's own tests can be run on the result from a
copy of the two folders outside this workspace (`cargo test --release` in
`vectorcraft-trace`): 376 unit and 11 boundary tests at this commit.

Ported pieces (not vendored) are credited where they live: CIEDE2000 in
`src/formats/mod.rs`, curve fitting and corner cutting in `src/bezier.rs`,
snap targets in `src/studio/snap.rs`.
