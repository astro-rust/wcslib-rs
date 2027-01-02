# wcslib

[Documentation](https://github.com/astro-rust/wcslib-rs/blob/main/docs/README.md) ·
[API](https://docs.rs/wcslib) ·
[Guide][guide] ·
[Examples](https://github.com/astro-rust/wcslib-rs/tree/main/examples) ·
[Changes](https://github.com/astro-rust/wcslib-rs/blob/main/CHANGELOG.md)

The crate `wcslib` is an experimental Rust wrapper of the C library
[WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) by Mark Calabretta. It
converts between the pixels of a FITS image, cube, spectrum or event list and
positions on the sky, frequencies and times.

| | |
| --- | --- |
| Why | To fill a gap: we found no crate on crates.io that gives access to WCSLIB, the library behind [`astropy.wcs`](https://docs.astropy.org/en/stable/wcs/). This one wraps it instead of writing it again. [What is wrapped and what is not][wrapped] |
| State | Version 0.1 of the crate, new and experimental. It bundles WCSLIB 8.10. [Tested](https://github.com/astro-rust/wcslib-rs/blob/main/docs/testing.md) on Linux, macOS, Windows and WebAssembly. The API can still change |
| License | MIT or Apache-2.0. WCSLIB, linked statically by default, is **LGPL-3.0-or-later**, see [Licenses](#licenses) |

```rust
use wcslib::{CelestialWcs, PixelOrigin, header};

fn main() -> Result<(), wcslib::Error> {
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
reports and pull requests. [How to contribute](https://github.com/astro-rust/wcslib-rs/blob/main/CONTRIBUTING.md)

## Install

```sh
cargo add wcslib
```

You need the latest stable Rust and a C11 compiler. The C source is in the crate
`wcslib-src`, so there is no library to install.

| Platform that CI tests | C compiler |
| --- | --- |
| Linux, x86-64 and ARM64 | GCC or Clang |
| macOS, Apple silicon | Xcode command line tools |
| Windows, x86-64 | Visual Studio C++ Build Tools, or GCC for the GNU target |
| WebAssembly, `wasm32-unknown-emscripten` | Emscripten, see [Browser](#browser) |

## Find your way

[Usage](https://github.com/astro-rust/wcslib-rs/blob/main/docs/usage.md) shows the common tasks.
The [guide] has more, with tables for users of Astropy and of WCSLIB in C.

| Task | Start with |
| --- | --- |
| Convert pixels of a sky image | [`CelestialWcs`], with `[longitude, latitude]` in degrees |
| Convert pixels of a cube, a spectrum or time | [`Wcs`], for up to 31 axes |
| Read an old or non-standard header | [`from_header_bytes_lenient`], which reports its repairs |
| Read alternates, tables and event lists | [`WcsHeader`] |
| Make a WCS from keyword values | [`Wcs::builder`] |
| Change or repair keyword values | [`WcsParams`], then [`into_wcs`] |
| Select or reorder axes | [`AxisSelector`] |
| Pixel size, footprint, cut-outs | [`image`] |
| Look at failures | [`Error`] for a call. [`Status`] for each row of [`Coordinates`] or [`Points`] |

Read the [conventions](https://github.com/astro-rust/wcslib-rs/blob/main/docs/usage.md#conventions) on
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

The crate compiles [WCSLIB 8.10 with fixes](https://github.com/astro-rust/wcslib-mirror/tree/3c8207416193bf4f6ab159b4aafe0b6474c7f5c5).
The AI coding agents Claude and Codex wrote the fixes for astro-rust. We ran
WCSLIB's tests. No human, including WCSLIB's author Mark Calabretta, has
reviewed the full patch set.

We proposed the fixes to Mark Calabretta on 1 January 2027. See
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md#upstream-status)
for the current status. We plan to use an upstream release once it includes
the fixes.

[`library()`] returns the version in use. To use an installed WCSLIB,
[build and link it with the same fixes](https://github.com/astro-rust/wcslib-rs/blob/main/docs/wcslib-fixes.md#use-a-system-library).

### Browser

WCSLIB needs a C library, so the target is `wasm32-unknown-emscripten`, not
`wasm32-unknown-unknown`. CI uses Emscripten 6.0.0. Compile and link with
`-sSUPPORT_LONGJMP=wasm`. [`check-browser.sh`](https://github.com/astro-rust/wcslib-rs/blob/main/scripts/check-browser.sh)
builds an example page and runs the tests in Node.

## Licenses

| Part | License |
| --- | --- |
| This crate | [MIT](https://github.com/astro-rust/wcslib-rs/blob/main/LICENSE-MIT) or [Apache-2.0](https://github.com/astro-rust/wcslib-rs/blob/main/LICENSE-APACHE), at your option |
| WCSLIB, in the crate `wcslib-src` | [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html), copyright Mark Calabretta. The fixes have the same license |

If you distribute a program with this crate, [section 4 of the
LGPL](https://www.gnu.org/licenses/lgpl-3.0.html#section4) applies:
among other things a notice, the license texts, and a way to relink with a modified WCSLIB.

[`CelestialWcs`]: https://docs.rs/wcslib/latest/wcslib/struct.CelestialWcs.html
[`Wcs`]: https://docs.rs/wcslib/latest/wcslib/struct.Wcs.html
[`Wcs::builder`]: https://docs.rs/wcslib/latest/wcslib/struct.Wcs.html#method.builder
[`WcsParams`]: https://docs.rs/wcslib/latest/wcslib/struct.WcsParams.html
[`into_wcs`]: https://docs.rs/wcslib/latest/wcslib/struct.WcsParams.html#method.into_wcs
[`WcsHeader`]: https://docs.rs/wcslib/latest/wcslib/header/struct.WcsHeader.html
[`Coordinates`]: https://docs.rs/wcslib/latest/wcslib/struct.Coordinates.html
[`Points`]: https://docs.rs/wcslib/latest/wcslib/struct.Points.html
[`Status`]: https://docs.rs/wcslib/latest/wcslib/struct.Status.html
[`AxisSelector`]: https://docs.rs/wcslib/latest/wcslib/enum.AxisSelector.html
[`Error`]: https://docs.rs/wcslib/latest/wcslib/enum.Error.html
[`library()`]: https://docs.rs/wcslib/latest/wcslib/fn.library.html
[`image`]: https://docs.rs/wcslib/latest/wcslib/image/index.html
[guide]: https://docs.rs/wcslib/latest/wcslib/guide/index.html
[`from_header_bytes_lenient`]: https://docs.rs/wcslib/latest/wcslib/struct.CelestialWcs.html#method.from_header_bytes_lenient
[wrapped]: https://docs.rs/wcslib/latest/wcslib/guide/index.html#what-is-wrapped
