# Design

## The path of a coordinate

All axes share the matrix step ([WCS Paper I](https://doi.org/10.1051/0004-6361:20021326)).
A cube can then use the sky branch for two axes and the linear branch for
frequency. To go from world coordinates to pixels, reverse the steps.

![After any prior distortion, subtract CRPIX and multiply by PC. After any
sequent distortion, scale by CDELT. Transform the intermediate world coordinates
by inverse projection and rotation, a spectral or logarithmic function, table
interpolation or addition of CRVAL, according to the axes.](coordinates.svg)

- A SIP correction uses offsets from the reference pixel `CRPIX`. TPV, TNX, ZPX
  and DSS act on the intermediate pixel coordinates after the matrix. With a
  `CD` matrix the scale is already included. WCSLIB uses `CD` for `PC` and 1
  for `CDELT`.
- On the sky, the inverse projection (for example `TAN`) gives native longitude
  and latitude. The rotation to the sky depends on `CRVAL`, `LONPOLE` and
  `LATPOLE`.

## The API

| Decision | Why | Not chosen |
| --- | --- | --- |
| `WcsParams` has values that can change, `Wcs` is checked and ready | WCSLIB's setup changes the values, for example to degrees. A `Wcs` is never half ready | One type that sets itself up on first use, as in C. Mistakes would appear late |
| `CelestialWcs` for images of the sky | Always `[longitude, latitude]`, also if the header has the latitude first | Only `Wcs`, where each caller looks up the axes |
| A `Status` for each row of a batch | One pixel outside the projection is normal and must not hide the others | An error for the whole batch, or NaN without a reason |
| The pixel origin is an argument | A wrong one shifts positions by a pixel, without an error | A fixed origin |
| Headers are read by the standard. The lenient read is a second function and reports its repairs. `ParseOptions` has the levels between | A repair is a guess, and a skipped card can move positions | Lenient by default, as in Astropy |
| `Error` carries WCSLIB's function, status and message | The message names the keyword. The kind can be matched | Status numbers |
| The caller supplies `-TAB` arrays | Any FITS reader works | A dependency on CFITSIO |

## The binding

| Decision | Why | Not chosen |
| --- | --- | --- |
| Small C functions read and write WCSLIB's structs. Rust declares none of them | The structs grow between releases. C code compiled with the real headers fits | bindgen, which needs libclang or a fixed layout |
| `Send` and `Clone`, not `Sync` | WCSLIB writes to the struct while it transforms | A lock in each call |
| WCSLIB is a crate of its own, `wcslib-src` | It has another license | C source in the wrapper |
| [Fixes to WCSLIB](wcslib-fixes.md) are made in C | Other users of WCSLIB can have the fix too | Workarounds in Rust |

Left out are deprecated functions, those for WCSLIB's own structs, and those that
need CFITSIO or PGPLOT: [the list with reasons](https://docs.rs/wcslib/latest/wcslib/guide/index.html#what-is-wrapped).
