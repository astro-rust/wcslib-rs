# Changelog

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).

## 0.1.0 (unreleased)

- `CelestialWcs` for images and `Wcs` for any number of axes: pixel to world and
  back for one position or many, into new or given memory, as rows or as separate
  columns. Each row has a `Status` with the reason of a failure.
- All projections, distortions (SIP, TPV, TNX, ZPX, DSS, TPD), spectral,
  logarithmic and `-TAB` axes of WCSLIB 8.10. `WcsParams::load_tables` takes the
  `-TAB` arrays from any FITS reader.
- `WcsHeader` for all representations of a header: images, image arrays in tables
  and pixel lists, at three levels of strictness, with a reason for each rejected card.
- `from_header_cards` and `from_header_bytes` for standard headers. Their
  `_lenient` forms also read and repair others, and return the `Repairs`.
- `to_header` writes a header that keeps the transformation.
- `Wcs::builder` and `WcsParams` for a WCS from keyword values. Rest values,
  `VELREF`, dates in MJD and other numbers without a default are an `Option`.
- Sub-images, comparison, mixed solutions, spectral translation and a change of
  the celestial system.
- Parts of WCSLIB on their own: units, projections, spherical geometry, spectral
  conversions, linear transformations, distortions and lookup tables.
- The `image` module: pixel scales, area and derivatives, footprint, WCS of cut-outs
  and binned images, pixels of another image, and which axes depend on each other.
- Errors that can be matched, with WCSLIB's message. `describe` prints everything
  that WCSLIB knows about a value.
- A guide with an example for each common task. The C name of each wrapped function
  and the names of Astropy's methods, such as `all_pix2world`, are search terms.
- `wcslib-src` builds WCSLIB 8.10 with fixes on Linux, macOS, Windows and Emscripten.
