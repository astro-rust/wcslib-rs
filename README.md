# wcslib_rust

Safe Rust access to [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) for two-dimensional celestial FITS images. A `Wcs` owns the initialized primary WCS of an image header and transforms batches in either direction.

## Build

Install a C compiler, `pkg-config`, and the WCSLIB development headers and shared library.
The crate requires WCSLIB 8.10 or later. The native build is tested on macOS and Linux
with 8.10. Browser and WebAssembly targets are outside this build's scope.

For a custom installation, add its `lib/pkgconfig` directory to `PKG_CONFIG_PATH` and
make the shared library visible to the runtime loader. On macOS with rustup, use
`DYLD_LIBRARY_PATH=/path/to/lib RUSTDOC="$(rustup which rustdoc)" "$(rustup which cargo)" test`
if the installation is outside the default library paths. On Linux, use the loader's
configured paths or `LD_LIBRARY_PATH`.

## Transform pixels

Give `Wcs::from_fits_cards` the space-padded, 80-byte ASCII cards of a FITS image header. For example, CFITSIO's `fits_hdr2str` supplies these records. With cards in hand, a transform looks like this:

```rust
use wcslib_rust::{PixelOrigin, Wcs};

fn first_pixel(cards: &[[u8; 80]]) -> Result<[f64; 2], Box<dyn std::error::Error>> {
    let mut wcs = Wcs::from_fits_cards(cards)?;
    let rows = wcs.pixel_to_world(&[[0.0, 0.0]], PixelOrigin::ZeroBased)?;
    Ok(rows[0]?)
}
```

Pixels are always `[axis_1, axis_2]`, with `[1.0, 1.0]` at the first pixel center in FITS convention. World coordinates are `[longitude_deg, latitude_deg]` in the header's frame even if the header lists latitude first or uses another angular unit. For an equatorial WCS this is `[RA_deg, Dec_deg]`. `ctype` returns the longitude and latitude axis types. `radesys` returns WCSLIB's reference system for equatorial or ecliptic axes when applicable. Retain the input header for further frame metadata, such as `EQUINOX` for FK4 or FK5.

Each batch returns one result per input. Invalid rows carry their WCSLIB status bits in FITS axis order or an error for non-finite coordinates or out-of-range latitude. Finite pixels outside the image can still have valid projected coordinates. Fatal WCSLIB errors carry the operation, numeric status, and library message. The parser reports the count of any rejected WCS cards as an error without changing WCSLIB's diagnostic settings.

Pass multiple positions as a single slice. The wrapper transforms large inputs
in bounded chunks and preserves input order.

The supported scope is projected celestial image headers, primary WCS, and transformations within the input celestial frame. Distortions, `-TAB` tables, alternate WCS selection, higher-dimensional axes, FITS file I/O, header repair, and celestial frame conversion are outside the current API.

The C adapter owns the WCSLIB structures and frees them when the Rust handle
is dropped. Rust validates cards and coordinates, borrows the handle exclusively
during each transform, and passes separate, sized scratch arrays to C. Each thread
can create its own handle. Host code must leave WCSLIB's process-wide configuration
unchanged while it is in use.

## Compare against direct WCSLIB

Run from the repository root using the same shared library for C and Rust. The two programs time setup separately, then time forward and inverse transforms on the same TAN header and pixels. The C program reuses preallocated arrays and uses one WCSLIB call per batch. Rust timings include safe API costs, including output allocation, finite-coordinate checks and bounded chunks. The last four columns give the same sample from both transforms for checking agreement.

```sh
pkg-config --modversion wcslib
cc -O3 benchmarks/direct.c $(pkg-config --cflags --libs wcslib) -o /tmp/wcs-direct
/tmp/wcs-direct
cargo run --release --example throughput
```

## License

The wrapper, documentation, and benchmarks are available under the [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) license, at your option.

### WCSLIB distribution

WCSLIB is installed separately and is licensed by Mark Calabretta under [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html). For redistribution of combined binaries, consult the GNU LGPL's [Combined Works provisions](https://www.gnu.org/licenses/lgpl-3.0.html#section4) for notices, license copies and relinking or shared library requirements. The [WCSLIB release mirror](https://github.com/astro-rust/wcslib-mirror/tree/v8.10) provides the matching source and license notices for 8.10.
