# wcslib_rust

[Documentation](https://docs.rs/wcslib_rust) ·
[Guide][guide] ·
[Examples](https://github.com/astro-rust/wcslib_rust/tree/main/examples) ·
[Changes](https://github.com/astro-rust/wcslib_rust/blob/main/CHANGELOG.md) ·
[WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/)

FITS world coordinates in Rust: convert between the pixels of an image, cube,
spectrum or event list and positions on the sky, frequencies and times. This
crate is a safe wrapper of the C library WCSLIB by Mark Calabretta, with its
projections, distortions, spectral axes, lookup tables, units and header repair.

The default build compiles WCSLIB and links it statically. WCSLIB has the
license **LGPL-3.0-or-later**, see [Licenses](#licenses).

```rust
use wcslib_rust::{CelestialWcs, PixelOrigin, header};

fn main() -> Result<(), wcslib_rust::Error> {
    let cards = header::cards([
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CRPIX1  = 100.0",
        "CRPIX2  = 50.0",
        "CRVAL1  = 83.63",
        "CRVAL2  = 22.01",
        "CDELT1  = -0.01",
        "CDELT2  = 0.01",
    ])?;
    let wcs = CelestialWcs::from_header_cards(&cards)?;
    let [ra, dec] = wcs.pixel_to_world_one([99.0, 49.0], PixelOrigin::ZeroBased)?;
    assert!((ra - 83.63).abs() < 1e-10 && (dec - 22.01).abs() < 1e-10);
    let [x, y] = wcs.world_to_pixel_one([ra, dec], PixelOrigin::ZeroBased)?;
    assert!((x - 99.0).abs() < 1e-9 && (y - 49.0).abs() < 1e-9);
    Ok(())
}
```

If your FITS reader returns the header as bytes, use `from_header_bytes`. The
[guide] has an example for every common task, and tables for users of Astropy
and of WCSLIB in C.

## Ten items to know

| Item | For |
| --- | --- |
| [`CelestialWcs`] | Images of the sky, with `[longitude, latitude]` in degrees |
| [`Wcs`] | Any number of axes: cubes, spectra, time. Ready to transform |
| [`Wcs::builder`] | A WCS from keyword values |
| [`WcsParams`] | Keyword values before the setup: change, repair, then [`into_wcs`] |
| [`WcsHeader`] | All representations of a header, tables, and cards that were rejected |
| [`PixelOrigin`] | Whether the first pixel is 0 or 1 |
| [`Coordinates`], [`Points`] | Results of many rows, with a [`Status`] for each |
| [`AxisSelector`] | Sub-images and a new order of axes |
| [`Error`] | Failure of a call, with WCSLIB's message |
| [`header::cards`] | Header cards from text |

## From pixel to world

[`Wcs`] runs the whole chain. Each step is also a type of its own, which works
without a header.

| Step | Result | Type |
| --- | --- | --- |
| 1. Distortion, before or after the matrix | corrected pixels | [`Distortion`] |
| 2. Reference pixel, matrix and scale | intermediate world coordinates | [`Linear`] |
| 3. Deprojection | native longitude and latitude | [`Projection`] |
| 4. Rotation on the sphere | celestial longitude and latitude | [`Celestial`], with step 3 |
| 3. on a spectral axis | frequency, wavelength or velocity | [`Spectral`] |
| 3. on a `-TAB` axis | any coordinate | [`Tabular`] |

[`Wcs::pixel_to_world_steps`] returns the intermediate results.

## Conventions

| Subject | Convention |
| --- | --- |
| First pixel | Explicit in each call: `ZeroBased` or `OneBased`. `CRPIX` counts from 1, as in FITS |
| Axis order | [`Wcs`]: as in the header. [`CelestialWcs`]: always longitude, latitude |
| Axis numbers | Count from 0. Fields named `fits_axis` and table columns count from 1 |
| Units | Degrees and SI units. WCSLIB converts the header, [`cunit`] has the result |
| Many rows | One slice, row by row: `n * naxis` numbers, or `[f64; 2]` for the sky |
| Bad rows | NaN and a [`Status`]. The other rows are valid |
| Headers | Read strictly. A card that is not standard is an error that names it. The guide shows the [lenient way][repair] |
| Threads | `Send` and `Clone`, not `Sync`: give each thread a clone |

## Not included

| Task | Look at |
| --- | --- |
| Read FITS files | [fitsio](https://crates.io/crates/fitsio), [fitsrs](https://crates.io/crates/fitsrs). This crate takes header cards and table arrays |
| Convert between ICRS, Galactic and other frames | [erfars](https://crates.io/crates/erfars), [sofars](https://crates.io/crates/sofars), [celestial-coords](https://crates.io/crates/celestial-coords). Results here stay in the frame of the header |
| Distortions in lookup tables (`CPDISja = 'Lookup'`, `D2IMDISj`) | [Astropy](https://docs.astropy.org/en/stable/wcs/) in Python. Headers that use them are refused here |

## Build

You need the latest stable Rust and a C11 compiler.

| System | C compiler |
| --- | --- |
| Linux | GCC or Clang |
| macOS | Xcode command line tools |
| Windows | Visual Studio C++ Build Tools, for the MSVC target |
| Browser | [Emscripten](#browser) |

The bundled library is WCSLIB 8.10 with
[fixes](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md). The
list ends with the changes that existing programs may notice. [`library()`]
returns the version in use. In a Git checkout, run `git submodule update --init` first.

### System library

The crate needs the same fixes in an installed library. WCSLIB releases do not
have them yet, so build the `fixes` branch. The environment variable confirms it.

```sh
git clone --branch fixes https://github.com/astro-rust/wcslib-mirror.git
cd wcslib-mirror
./configure --prefix="$HOME/wcslib" --disable-fortran --disable-flex \
    --without-pgplot --without-cfitsio
make && make install

export PKG_CONFIG_PATH="$HOME/wcslib/lib/pkgconfig" WCSLIB_SYSTEM_HAS_FIXES=1
cargo build --no-default-features
```

The program must find the shared library when it runs, for example through
`LD_LIBRARY_PATH`. Do not build the library with `WCSTRIG_MACRO`, which loses
exact values at multiples of 90°. Every crate that depends on `wcslib_rust` has to disable the
default features.

### Browser

WCSLIB needs a C library, so the target is `wasm32-unknown-emscripten`, not
`wasm32-unknown-unknown`. Tested with Rust 1.101.0, Emscripten 6.0.0, Node 26 and
Chromium 161. Compile and link with `-sSUPPORT_LONGJMP=wasm`.
[`check-browser.sh`](https://github.com/astro-rust/wcslib_rust/blob/main/scripts/check-browser.sh)
builds an example page and runs the tests in Node.

## Coverage of WCSLIB

The C names of wrapped functions are search terms in the documentation. Try `wcsp2s`.

| WCSLIB header | Module | Functions | In Astropy |
| --- | --- | ---: | --- |
| `wcs.h` | the crate root, [`axis`], [`compare`], [`keywords`], [`mixed`] | 15 of 23 | yes, without `wcsccs` |
| `wcshdr.h` | [`header`] | 5 of 7 | yes |
| `wcsfix.h` | [`fix`] | 8 of 10 | yes, without `wcspcx` |
| `wcsunits.h` | [`units`] | 3 of 6 | only to repair headers |
| `lin.h` | [`linear`] | 9 of 15 | the matrices |
| `dis.h` | [`distortion`] | 11 of 17 | only in transforms |
| `cel.h` | [`celestial`] | 6 of 9 | the parameters |
| `prj.h` | [`projection`] | 90 of 94 | yes |
| `sph.h` | [`sphere`] | 4 of 4 | no |
| `spc.h`, `spx.h` | [`spectral`] | 37 of 46 | only in transforms |
| `log.h` | [`logarithmic`] | 2 of 2 | only in transforms |
| `tab.h`, `wtbarr.h` | [`tabular`] | 9 of 12 | the parameters |
| `fitshdr.h` | [`header::fits_records`] | 1 of 1 | no |
| `wcserr.h`, `wcsprintf.h` | [`error`] | used inside | messages |

Most functions that are left out are deprecated forms of others or belong to the
C structs. Each module lists those of its header. Of the other headers:

| Left out | Reason |
| --- | --- |
| `wcsini`, `wcsnpv`, `wcsnps` | Use limits for the whole process. `wcsinit` gets them as arguments |
| `wcstrim` | Frees members that other functions read |
| `wcssize`, `auxsize`, `wcsenq`, `wcserr_size` | Report internal state of the C structs |
| `wcsperr`, `wcserr_prt` | Print what [`Error`] shows |
| `fits_read_wcstab` | Needs CFITSIO. [`into_wcs_with_tables`] takes the arrays from any reader |
| `wcserr_set`, `wcserr_copy`, `wcsprintf`, `wcsfprintf`, `wcsutil_*` | For internal use by WCSLIB |
| `cosd`, `sind`, `sincosd`, `tand`, `acosd`, `asind`, `atand`, `atan2d` | Trigonometric functions in degrees, used inside WCSLIB |
| PGSBOX, Fortran wrappers, utility programs | Not part of the C library |

## Licenses

| Part | License |
| --- | --- |
| This crate | [MIT](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-APACHE), at your option |
| WCSLIB, in the crate `wcslib-src` | [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html), copyright Mark Calabretta. The fixes have the same license |

If you distribute a program with this crate, in WebAssembly too, section 4 of
the [LGPL](https://www.gnu.org/licenses/lgpl-3.0.html#section4) applies to its
WCSLIB part: notices, and a way to relink with a modified WCSLIB.

[`CelestialWcs`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.CelestialWcs.html
[`Wcs`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Wcs.html
[`Wcs::builder`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Wcs.html#method.builder
[`WcsParams`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.WcsParams.html
[`into_wcs`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.WcsParams.html#method.into_wcs
[`WcsHeader`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/header/struct.WcsHeader.html
[`PixelOrigin`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/enum.PixelOrigin.html
[`Coordinates`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Coordinates.html
[`Points`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Points.html
[`Status`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Status.html
[`AxisSelector`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/enum.AxisSelector.html
[`Error`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/enum.Error.html
[`header::cards`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/header/fn.cards.html
[`header::fits_records`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/header/fn.fits_records.html
[`Distortion`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/distortion/struct.Distortion.html
[`Linear`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/linear/struct.Linear.html
[`Projection`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/projection/struct.Projection.html
[`Celestial`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/celestial/struct.Celestial.html
[`Spectral`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/spectral/struct.Spectral.html
[`Tabular`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/tabular/struct.Tabular.html
[`Wcs::pixel_to_world_steps`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Wcs.html#method.pixel_to_world_steps
[`cunit`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.WcsParams.html#method.cunit
[`library()`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/fn.library.html
[`into_wcs_with_tables`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.WcsParams.html#method.into_wcs_with_tables
[`axis`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/axis/index.html
[`compare`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/compare/index.html
[`keywords`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/keywords/index.html
[`mixed`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/mixed/index.html
[`header`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/header/index.html
[`fix`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/fix/index.html
[`units`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/units/index.html
[`linear`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/linear/index.html
[`distortion`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/distortion/index.html
[`celestial`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/celestial/index.html
[`projection`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/projection/index.html
[`sphere`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/sphere/index.html
[`spectral`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/spectral/index.html
[`logarithmic`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/logarithmic/index.html
[`tabular`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/tabular/index.html
[`error`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/error/index.html
[guide]: https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html
[repair]: https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html#repair-a-non-standard-header
