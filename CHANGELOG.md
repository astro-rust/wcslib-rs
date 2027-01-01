# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## Unreleased

- Pixel derivatives now reject an invalid center. Sky derivatives also reject
  latitudes beyond a pole on linear axes.

## 0.1.0 (2027-01-01)

The first version of the crate `wcslib`: an experimental wrapper of the C library
WCSLIB 8.10.

- **Transform** pixels to world coordinates and back, one or many, with a status
  for each row: `CelestialWcs` for images of the sky, `Wcs` for any number of axes.
- **All of WCSLIB's** projections, distortions (SIP, TPV, TNX, ZPX, DSS, TPD) and
  spectral, logarithmic and `-TAB` axes.
- **Read and write headers**: images, table columns and event lists, with alternates.
  The lenient read repairs old headers and reports what it changed.
- **Work with a WCS**: build it from values, select axes, cut out and bin, compare,
  translate spectral axes, pixel sizes and footprints.

The crate `wcslib-src` compiles WCSLIB 8.10 with fixes that its author has
not reviewed. CI tests Linux, macOS, Windows and Emscripten.
