# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## 0.1.0 (unreleased)

The first version: an experimental wrapper of the C library WCSLIB 8.10.

- **Transform** pixels to world coordinates and back, one or many, with a status
  for each row: `CelestialWcs` for images of the sky, `Wcs` for any number of axes.
- **All of WCSLIB's** projections, distortions (SIP, TPV, TNX, ZPX, DSS, TPD) and
  spectral, logarithmic and `-TAB` axes.
- **Read and write headers**: images, table columns and event lists, with alternates.
  The lenient read repairs old headers and reports what it changed.
- **Work with a WCS**: build it from values, select axes, cut out and bin, compare,
  translate spectral axes, pixel sizes and footprints.
- **Parts of WCSLIB on their own**: units, projections, spherical geometry and more.
- **A guide** with an example for each common task, and tables for users of Astropy
  and of WCSLIB in C.

The crate `wcslib-src` 8.10.0 compiles WCSLIB 8.10 with fixes that its author has
not reviewed. CI tests Linux, macOS, Windows and Emscripten.

Not included: distortions in lookup tables, conversion between sky frames, and
reading FITS files.
