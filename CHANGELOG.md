# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## 0.1.0 (2027-01-01)

The first release of `wcslib` provides an experimental Rust API for WCSLIB 8.10.

- **Transform** pixels to world coordinates and back, one or many, with a status
  for each row. Use `CelestialWcs` for sky images and `Wcs` for any number of axes.
- **Use all 28 projections**, distortions (SIP, TPV, TNX, ZPX, DSS, TPD) and
  spectral, logarithmic and `-TAB` axes.
- **Read and write WCS cards** for images, table columns and pixel lists, with
  alternates. The lenient reader repairs old headers and reports what it changed.
  Of the distortions, only native TPV can be written to a table. Mixed distortions
  in an image may require `Wcs::write_distortion_as_tpd`.
- **Work with a WCS** built from values or a header. Select axes, cut out and bin
  images, compare WCS descriptions, translate spectral axes and compute pixel
  sizes and footprints. Pixel derivatives require a valid center and valid
  neighboring samples.

The crate `wcslib-src` compiles WCSLIB 8.10 with fixes that its author has
not reviewed. CI tests Linux, macOS, Windows and Emscripten.
