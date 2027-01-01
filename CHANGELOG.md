# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## 0.1.0 (unreleased)

- `CelestialWcs` for images and `Wcs` for any number of axes: pixel to world and
  back, one position or many, with a status for each row.
- All projections, distortions (SIP, TPV, TNX, ZPX, DSS, TPD), spectral,
  logarithmic and `-TAB` axes of WCSLIB 8.10.
- Header reading at three levels of strictness, for images, image arrays in
  tables and pixel lists, with a reason for each rejected card.
- Header repair with a report, and header writing that keeps the transformation.
- `Wcs::builder` and `WcsParams` for a WCS from keyword values.
- Sub-images, comparison, mixed solutions, spectral translation and a change of
  the celestial system.
- Parts of WCSLIB on their own: units, projections, spherical geometry, spectral
  conversions, linear transformations, distortions and lookup tables.
- `wcslib-src` builds WCSLIB 8.10 with fixes on Linux, macOS, Windows and Emscripten.
