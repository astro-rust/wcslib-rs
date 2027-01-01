# Design

The decisions that shape the API, each with the alternative that was not chosen.
Comments on them are welcome.

## Layers

```text
Wcs, CelestialWcs, Projection, ...   src/*.rs       safe types, checks of all input
private extern "C" blocks            src/*.rs       opaque pointers and numbers
C shim                               src/shim/*.c   compiled against WCSLIB's headers
WCSLIB 8.10 with fixes               wcslib-src     or an installed library
```

The coordinate mathematics stays in WCSLIB. Only `src/image.rs` derives quantities
from its results, such as pixel sizes and footprints.

## The API

| Decision | Reason | Not chosen |
| --- | --- | --- |
| Two types for two states. `WcsParams` has keyword values that can change. `into_wcs` runs `wcsset` and gives a `Wcs`, which is always ready. `into_params` goes back | `wcsset` checks the values and changes them, for example to degrees. A type that is always set up cannot be used too early or be out of date | One type with setters that runs `wcsset` when needed, as in C. A mistake in a keyword would then appear at the first transformation |
| `CelestialWcs` for images of the sky, around a `Wcs` with two axes | Results are always `[longitude, latitude]`, also if the header has the latitude first. Points are `[f64; 2]` | Only the general `Wcs`. Each caller would look up the axis order |
| Batches with a `Status` for each row | One pixel outside the projection is normal and must not hide the others. Its values are NaN, and its status names the axes and the reason | An error for the whole call, or NaN without a reason |
| The pixel origin is an argument of each call | FITS counts from 1, arrays count from 0, and a wrong choice shifts positions by one pixel without an error | A fixed origin, or a setting of the WCS that is far from the call |
| Headers are read as the standard says. Another form of a WCS keyword is an error that names the card. The lenient read accepts and repairs more, and returns what it did | A card that is skipped can change positions without a sign. A repair is a guess, which the caller should see | The lenient read as the default, as in Astropy |
| `ParseOptions` has three levels (`strict`, `standard`, `relaxed`) and flags | WCSLIB has a flag for each old keyword form. Most callers need one of three sets | The flags alone |
| One `Error` for a failed call, with WCSLIB's function, status and message | WCSLIB's messages name the keyword and the value. The kind can be matched without parsing text | Status numbers, or an error type for each WCSLIB module |
| Values without a default, such as `RESTFRQ`, are an `Option` | WCSLIB uses a special number, `UNDEFINED`, or 0 | The same numbers in Rust |
| The caller supplies `-TAB` arrays | Any FITS reader works, and the crate needs no CFITSIO | `fits_read_wcstab`, which needs CFITSIO |

## The binding

| Decision | Reason | Not chosen |
| --- | --- | --- |
| Rust declares no struct of WCSLIB. Small C functions read and write the members | WCSLIB adds members between releases. A shim compiled with the real headers fits each of them. `scripts/check-shim.py` compares the declarations of these functions with C | bindgen, which fixes the layout when it runs or needs libclang on the user's machine |
| One C struct on the heap for each Rust value, freed in `Drop`. `Clone` is WCSLIB's deep copy | The structs point to memory of their own | Structs inside Rust values, which move |
| `Send`, not `Sync`. Transformations take `&self` | WCSLIB writes to members of the struct while it transforms. A clone for each thread needs no lock | A lock in each call, or `&mut self` |
| Text that WCSLIB prints is captured under a lock. Functions that change defaults of the whole process are not wrapped | A library should not print, and two crates in a program should not change each other's settings | Direct access to both |
| WCSLIB is in a crate of its own, `wcslib-src` | It has another license, and Cargo allows only one crate to link it into a program | The C source in the wrapper |
| Defects in WCSLIB are fixed in C | See [the fixes](wcslib-fixes.md) | Workarounds in Rust, which other users of WCSLIB would not get |

## What is not wrapped

Mostly deprecated forms, functions for the C structs themselves, functions that
print, and those that need CFITSIO or PGPLOT. The guide has
[the table with the reasons](https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html#what-is-wrapped).
