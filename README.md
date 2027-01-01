# wcslib_rust

[Documentation](https://github.com/astro-rust/wcslib_rust/blob/main/docs/README.md) ·
[API](https://docs.rs/wcslib_rust) ·
[Guide][guide] ·
[Examples](https://github.com/astro-rust/wcslib_rust/tree/main/examples) ·
[Changes](https://github.com/astro-rust/wcslib_rust/blob/main/CHANGELOG.md)

An experimental Rust wrapper of the C library
[WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) by Mark Calabretta.
It converts between the pixels of a FITS image, cube, spectrum or event list and
positions on the sky, frequencies and times.

| | |
| --- | --- |
| Why | To fill a gap: we found no crate on crates.io that gives access to WCSLIB, the library behind [`astropy.wcs`](https://docs.astropy.org/en/stable/wcs/). This one wraps it instead of writing it again. [205 of its 283 functions][wrapped] are wrapped or used |
| State | Version 0.1, new and experimental. [Tested](https://github.com/astro-rust/wcslib_rust/blob/main/docs/testing.md) on Linux, macOS, Windows and WebAssembly. The API can still change |
| License | MIT or Apache-2.0. WCSLIB, linked statically by default, is **LGPL-3.0-or-later**, see [Licenses](#licenses) |

```rust
use wcslib_rust::{CelestialWcs, PixelOrigin, header};

fn main() -> Result<(), wcslib_rust::Error> {
    let cards = header::cards([
        "CTYPE1  = 'RA---TAN'", "CRPIX1  = 100.0", "CRVAL1  = 83.63", "CDELT1  = -0.01",
        "CTYPE2  = 'DEC--TAN'", "CRPIX2  =  50.0", "CRVAL2  = 22.01", "CDELT2  =  0.01",
    ])?;
    let wcs = CelestialWcs::from_header_cards(&cards)?;
    let [ra, dec] = wcs.pixel_to_world_one([99.0, 49.0], PixelOrigin::ZeroBased)?;
    println!("{ra:.4} {dec:.4}"); // 83.6300 22.0100, in degrees
    let [x, y] = wcs.world_to_pixel_one([ra, dec], PixelOrigin::ZeroBased)?;
    assert!((x - 99.0).abs() < 1e-9 && (y - 49.0).abs() < 1e-9);
    Ok(())
}
```

**Feedback is welcome**: on the design, the API and what is missing. So are bug
reports and pull requests. [How to contribute](https://github.com/astro-rust/wcslib_rust/blob/main/CONTRIBUTING.md)

## Install

```sh
cargo add wcslib_rust
```

You need the latest stable Rust and a C11 compiler. The C source is in the crate
`wcslib-src`, so there is no library to install.

| Platform that CI tests | C compiler |
| --- | --- |
| Linux, x86-64 | GCC or Clang |
| macOS, Apple silicon | Xcode command line tools |
| Windows, x86-64, MSVC target | Visual Studio C++ Build Tools |
| WebAssembly, `wasm32-unknown-emscripten` | Emscripten, see [Browser](#browser) |

## Find your way

[Usage](https://github.com/astro-rust/wcslib_rust/blob/main/docs/usage.md) shows the common tasks.
The [guide] has more, with tables for users of Astropy and of WCSLIB in C.

| Task | Start with |
| --- | --- |
| Convert pixels of a sky image | [`CelestialWcs`], with `[longitude, latitude]` in degrees |
| Convert pixels of a cube, a spectrum or time | [`Wcs`], for any number of axes |
| Read an old or non-standard header | [`from_header_bytes_lenient`], which reports its repairs |
| Read alternates, tables and event lists | [`WcsHeader`] |
| Make a WCS from keyword values | [`Wcs::builder`] |
| Change or repair keyword values | [`WcsParams`], then [`into_wcs`] |
| Select or reorder axes | [`AxisSelector`] |
| Pixel size, footprint, cut-outs | [`image`] |
| Look at failures | [`Error`] for a call. [`Status`] for each row of [`Coordinates`] or [`Points`] |

[`Wcs`] runs the whole chain from pixel to world, and [`Wcs::pixel_to_world_steps`]
returns the intermediate results. The steps also work on their own, without a
header: [`Distortion`], [`Linear`], [`Projection`], [`Celestial`], [`Spectral`],
[`logarithmic`] and [`Tabular`].

Read the [conventions](https://github.com/astro-rust/wcslib_rust/blob/main/docs/usage.md#conventions) on
pixel origin, axis order and units before you compare numbers.

## Not included

| Task | Look at |
| --- | --- |
| Read FITS files | [fitsio](https://crates.io/crates/fitsio), [fitsrs](https://crates.io/crates/fitsrs). This crate takes header cards and table arrays |
| Convert between ICRS, Galactic and other frames | [erfars](https://crates.io/crates/erfars), [sofars](https://crates.io/crates/sofars), [celestial-coords](https://crates.io/crates/celestial-coords). Results here stay in the frame of the header |
| Distortions in lookup tables (`CPDISja = 'Lookup'`, `D2IMDISj`) | [Astropy](https://docs.astropy.org/en/stable/wcs/) in Python. Headers that use them are refused here |

## Other WCS crates

Those below are written in Rust and need no C compiler. There are more on
[crates.io](https://crates.io/search?q=wcs).

- [`wcs`](https://crates.io/crates/wcs) by the CDS: images of the sky, on the projections of [`mapproj`](https://crates.io/crates/mapproj).
- [`celestial-wcs`](https://crates.io/crates/celestial-wcs): WCS transformations, part of a family of astronomy crates.
- [`starlink-ast`](https://crates.io/crates/starlink-ast): a port of the Starlink AST library, with FITS WCS and sky, spectral and time frames.

## WCSLIB and its fixes

The crate compiles WCSLIB 8.10 with
[fixes](https://github.com/astro-rust/wcslib-mirror/blob/264d898bf6217e781865f93705a392ea6cc04c98/FIXES.md)
that were made while the wrapper was written. WCSLIB's author has not reviewed
them. They are on a side branch, not a fork: they are meant for WCSLIB, and the
branch ends when a release has them. [About the fixes](https://github.com/astro-rust/wcslib_rust/blob/main/docs/wcslib-fixes.md)

[`library()`] returns the version in use.

### System library

An installed WCSLIB works if it has the same fixes, which no release has yet. See
[how to build and link it](https://github.com/astro-rust/wcslib_rust/blob/main/docs/wcslib-fixes.md#use-a-system-library).

### Browser

WCSLIB needs a C library, so the target is `wasm32-unknown-emscripten`, not
`wasm32-unknown-unknown`. CI uses Emscripten 6.0.0. Compile and link with
`-sSUPPORT_LONGJMP=wasm`. [`check-browser.sh`](https://github.com/astro-rust/wcslib_rust/blob/main/scripts/check-browser.sh)
builds an example page and runs the tests in Node.

## Licenses

| Part | License |
| --- | --- |
| This crate | [MIT](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-APACHE), at your option |
| WCSLIB, in the crate `wcslib-src` | [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html), copyright Mark Calabretta. The fixes have the same license |

If you distribute a program with this crate, in WebAssembly too, [section 4 of the
LGPL](https://www.gnu.org/licenses/lgpl-3.0.html#section4) applies: among other
things a notice, the license texts, and a way to relink with a modified WCSLIB. The
license text decides.

[`CelestialWcs`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.CelestialWcs.html
[`Wcs`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Wcs.html
[`Wcs::builder`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Wcs.html#method.builder
[`WcsParams`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.WcsParams.html
[`into_wcs`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.WcsParams.html#method.into_wcs
[`WcsHeader`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/header/struct.WcsHeader.html
[`Coordinates`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Coordinates.html
[`Points`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Points.html
[`Status`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Status.html
[`AxisSelector`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/enum.AxisSelector.html
[`Error`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/enum.Error.html
[`Distortion`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/distortion/struct.Distortion.html
[`Linear`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/linear/struct.Linear.html
[`Projection`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/projection/struct.Projection.html
[`Celestial`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/celestial/struct.Celestial.html
[`Spectral`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/spectral/struct.Spectral.html
[`Tabular`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/tabular/struct.Tabular.html
[`Wcs::pixel_to_world_steps`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.Wcs.html#method.pixel_to_world_steps
[`library()`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/fn.library.html
[`image`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/image/index.html
[`logarithmic`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/logarithmic/index.html
[guide]: https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html
[`from_header_bytes_lenient`]: https://docs.rs/wcslib_rust/latest/wcslib_rust/struct.CelestialWcs.html#method.from_header_bytes_lenient
[wrapped]: https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html#what-is-wrapped
