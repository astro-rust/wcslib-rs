# Design

## The path of a coordinate

WCSLIB runs this chain, with the names of [WCS Paper I](https://doi.org/10.1051/0004-6361:20021326).
From world to pixel it goes back the same way.

```mermaid
flowchart TB
    pixel(["Pixel coordinates"])
    prior["Distortion of pixels<br/>SIP"]
    matrix["Linear transformation<br/>subtract CRPIX, multiply by PC or CD"]
    inter(["Intermediate pixel coordinates"])
    sequent["Distortion after the matrix<br/>TPV, TNX, ZPX, DSS"]
    scale["Scale by CDELT"]
    iwc(["Intermediate world coordinates"])
    proj["Projection, such as TAN"]
    native(["Native longitude and latitude"])
    rot["Celestial rotation<br/>CRVAL, LONPOLE, LATPOLE"]
    spec["Spectral or -LOG function"]
    tab["-TAB lookup table"]
    lin["Add CRVAL"]
    world(["World coordinates"])
    pixel --> matrix --> inter --> scale --> iwc
    pixel -. "if any" .-> prior -.-> matrix
    inter -. "if any" .-> sequent -.-> scale
    iwc -- "sky" --> proj --> native --> rot --> world
    iwc -- "spectral, -LOG" --> spec --> world
    iwc -- "-TAB" --> tab --> world
    iwc -- "linear" --> lin --> world
```

`Wcs` runs all of it, and `pixel_to_world_steps` also returns the intermediate world
and the native coordinates. Most steps are also types of their own: `Distortion`, `Linear`,
`Projection`, `Celestial`, `Spectral` and `Tabular`. The module `logarithmic` has
functions for `-LOG`.

## The API

| Decision | Why | Not chosen |
| --- | --- | --- |
| `WcsParams` has values that can change, `Wcs` is checked and ready | WCSLIB's setup changes the values, for example to degrees. A `Wcs` is never half ready | One type that sets itself up on first use, as in C. Mistakes would appear late |
| `CelestialWcs` for images of the sky | Always `[longitude, latitude]`, also if the header has the latitude first | Only `Wcs`, where each caller looks up the axes |
| A `Status` for each row of a batch | One pixel outside the projection is normal and must not hide the others | An error for the whole batch, or NaN without a reason |
| The pixel origin is an argument | A wrong one shifts positions by a pixel, without an error | A fixed origin |
| Headers are read by the standard. The lenient read is a second function and reports its repairs | A repair is a guess, and a skipped card can move positions | Lenient by default, as in Astropy |
| Three levels of parsing and flags | WCSLIB has a flag for each old keyword form. Most callers need one of three sets | Only the flags |
| `Error` carries WCSLIB's function, status and message | The message names the keyword. The kind can be matched | Status numbers |
| The caller supplies `-TAB` arrays | Any FITS reader works | A dependency on CFITSIO |

## The binding

| Decision | Why | Not chosen |
| --- | --- | --- |
| Small C functions read and write WCSLIB's structs. Rust declares none of them | The structs grow between releases. C code compiled with the real headers fits | bindgen, which needs libclang or a fixed layout |
| `Send` and `Clone`, not `Sync` | WCSLIB writes to the struct while it transforms | A lock in each call |
| Printed text is captured, and process-wide defaults are not exposed | A library should not print or change the settings of others | Direct access |
| WCSLIB is a crate of its own, `wcslib-src` | It has another license | C source in the wrapper |
| Defects of WCSLIB are [fixed in C](wcslib-fixes.md) | Other users of WCSLIB can have the fix too | Workarounds in Rust |

Left out are deprecated functions, those for WCSLIB's own structs, and those that
need CFITSIO or PGPLOT: [the list with reasons](https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html#what-is-wrapped).
