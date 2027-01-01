# wcslib_rust

Safe Rust access to [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) for celestial FITS image coordinates.

Run the [pixel-to-sky example](https://github.com/astro-rust/wcslib_rust/blob/main/examples/pixel_to_sky.rs)
with `cargo run --locked --example pixel_to_sky`. It prints ICRS coordinates
for a few pixels and shows a recoverable row error.

## Scope

`CelestialWcs` reads a primary or explicitly selected alternate coordinate solution
from a strictly parsed two-dimensional celestial FITS image header. It uses
WCSLIB projections such as TAN, SIN, CAR and AIT. It transforms batches between
pixels in FITS axis order and longitude/latitude in degrees in the header's frame.

The wrapper exposes the core projection step also used by Astropy WCS and
has no Python runtime dependency. Its scope excludes distortions such as
SIP, `-TAB` lookup tables, higher-dimensional images, FITS file I/O, header
repair and celestial frame conversion.
[Full WCSLIB manual](https://github.com/astro-rust/wcslib-mirror/blob/v8.10/wcslib.pdf)

## Native build

We support the [latest stable Rust](https://github.com/rust-lang/rust/releases/latest).
The default build also needs a C11 compiler. It builds
WCSLIB 8.10 from source using `cc` and the generated scanners shipped with
the release. On Windows, use the Visual Studio C++ Build Tools and a Windows
SDK for the MSVC Rust target. A Git checkout needs its source submodule:

```sh
git submodule update --init
cargo test --locked
```

The Cargo archive for `wcslib-src` includes the C sources. Cargo builds them
without downloading WCSLIB or running Flex or configure. For editor setup and
the development environment, see the [contribution guide](https://github.com/astro-rust/wcslib_rust/blob/main/CONTRIBUTING.md).

### System WCSLIB

The crate needs WCSLIB 8.10 with the
[fixes of the astro-rust mirror](https://github.com/astro-rust/wcslib-mirror/compare/v8.10...fixes),
which the bundled source includes. WCSLIB releases and the packages of
distributions do not have them yet. To link an installed library, build it from
the [`fixes` branch](https://github.com/astro-rust/wcslib-mirror/tree/fixes),
disable default features and confirm the choice with an environment variable.
The library is found by `pkg-config`.

```sh
pkg-config --modversion wcslib
WCSLIB_SYSTEM_HAS_FIXES=1 cargo test --locked --no-default-features
```

For a custom installation, add its `lib/pkgconfig` directory to `PKG_CONFIG_PATH` and
make the shared library visible to the runtime loader. On macOS with rustup, use
`DYLD_LIBRARY_PATH=/path/to/lib RUSTDOC="$(rustup which rustdoc)" "$(rustup which cargo)" test --no-default-features`
if the installation is outside the default library paths. On Linux, use the loader's
configured paths or `LD_LIBRARY_PATH`.

Cargo unifies features across dependency paths. A system build needs every
dependent crate to leave the `bundled` feature disabled.

The [docs.rs build](https://docs.rs/about/builds) renders the API with `DOCS_RS=1`.
Running examples and doctests builds or links WCSLIB normally.

## Transform pixels

Give `CelestialWcs::from_fits_cards` the space-padded, 80-byte ASCII cards of a FITS image
header. For contiguous header bytes, use `CelestialWcs::from_header_bytes`. It accepts
complete cards, including standard space padding after END. CFITSIO's
`fits_hdr2str` can supply the logical cards. Pass only the header bytes and omit
the trailing C string terminator.

Both constructors select the primary solution. To select alternate `A`, use
`CelestialWcs::from_fits_cards_with_key(&cards, 'A')` or
`CelestialWcs::from_header_bytes_with_key(&bytes, 'A')`. Keys are a space for the
primary and uppercase `A` through `Z` for alternates. A missing key returns
an error. Each call parses the entire header and sets up the selected solution.
If present, `NAXIS` and the selected solution's `WCSAXES` must be 2. Other
solutions can declare 1 to 32 axes. Distortion locator cards anywhere in the
header cause an error. Logical cards without `NAXIS` can describe a
two-dimensional solution using their WCS keywords. [WCSLIB header parser](https://github.com/astro-rust/wcslib-mirror/blob/v8.10/C/wcshdr.h#L397-L411)

This example constructs a TAN header, transforms a batch and round-trips the
two valid rows.

```rust
use wcslib_rust::error::CoordinateError;
use wcslib_rust::{CelestialWcs, PixelOrigin};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cards = [
        "SIMPLE  =                    T",
        "BITPIX  =                  -64",
        "NAXIS   =                    2",
        "NAXIS1  =                   32",
        "NAXIS2  =                   32",
        "CTYPE1  = 'RA---TAN'",
        "CTYPE2  = 'DEC--TAN'",
        "CRPIX1  =                  1.0",
        "CRPIX2  =                  1.0",
        "CRVAL1  =                 83.0",
        "CRVAL2  =                 22.0",
        "CDELT1  =               -0.025",
        "CDELT2  =                0.025",
        "RADESYS = 'ICRS'",
        "END",
    ]
    .map(|text| {
        let mut card = [b' '; 80];
        card[..text.len()].copy_from_slice(text.as_bytes());
        card
    });

    let wcs = CelestialWcs::from_fits_cards(&cards)?;
    let origin = PixelOrigin::ZeroBased;
    let pixels = [[0.0, 0.0], [0.0, 10.0], [f64::NAN, 0.0]];
    let world = wcs.pixel_to_world(&pixels, origin)?;
    let sky = [world[0]?, world[1]?];
    assert!((sky[0][0] - 83.0).abs() < 1e-10);
    assert!((sky[0][1] - 22.0).abs() < 1e-10);
    assert_eq!(world[2], Err(CoordinateError::NonFiniteInput));

    let back = wcs.world_to_pixel(&sky, origin)?;
    for (row, &[x, y]) in back.into_iter().zip(&pixels[..2]) {
        let [actual_x, actual_y] = row?;
        assert!((actual_x - x).abs() < 1e-10 && (actual_y - y).abs() < 1e-10);
    }
    Ok(())
}
```

### Coordinate and error conventions

| Interface | First pixel center and axis order | Celestial result | Failure reporting |
| --- | --- | --- | --- |
| Rust wrapper | Explicit zero or one origin, `[axis_1, axis_2]` | Longitude and latitude in degrees in the header frame | One `CoordinateError` per invalid row. A call failure returns `Error` |
| WCSLIB `wcsp2s` / `wcss2p` | One-based FITS pixels, FITS axis order | Degrees at the longitude and latitude axis indices | Per-row `stat` bit mask and integer call status |
| Astropy `WCS.wcs_pix2world` / `wcs_world2pix` | `origin=0` or `1`, `(x, y)` | FITS world-axis order and celestial degrees by default | Invalid coordinate values can be NaN. Call errors raise exceptions |
| Astropy `pixel_to_world` / `world_to_pixel` | Zero-based `(x, y)` pixel coordinates | A `SkyCoord` for a 2D celestial WCS | Invalid values can be NaN. Call errors raise exceptions |

[Astropy core WCS methods](https://docs.astropy.org/en/stable/api/astropy.wcs.WCS.html#astropy.wcs.WCS.wcs_pix2world) ·
[Astropy high-level WCS API](https://docs.astropy.org/en/stable/wcs/wcsapi.html)

For an equatorial WCS, the Rust result is `[RA_deg, Dec_deg]` even when the
header lists latitude first or uses another angular unit. `longitude_ctype`
and `latitude_ctype` give the axis types. `celestial_axis_indices()` gives
both zero-based FITS axis indices in that same order, for example `[1, 0]`
when `CTYPE1` is declination and `CTYPE2` is right ascension. `radesys` gives
the reference system when applicable. Retain the header for metadata such as
`EQUINOX`.

For pixel-to-world, a WCSLIB row mask refers to the input pixel axes. For
world-to-pixel, use `celestial_axis_indices()` to interpret the mask for the
longitude and latitude inputs. Bit 0 corresponds to FITS axis 1 and bit 1 to
FITS axis 2. A failed celestial projection can flag both elements.
[WCSLIB pixel-to-world status](https://github.com/astro-rust/wcslib-mirror/blob/v8.10/C/wcs.h#L733-L737) ·
[WCSLIB world-to-pixel status](https://github.com/astro-rust/wcslib-mirror/blob/v8.10/C/wcs.h#L802-L806)

The bundled build uses [WCSLIB's degree functions](https://github.com/astro-rust/wcslib-mirror/blob/v8.10/C/wcstrig.h#L47-L56)
to preserve exact sines and cosines at multiples of 90°. For example, with
TAN centered at (0°, 0°), both (−90°, 0°) and (270°, 0°) lie on the
[projection horizon](https://github.com/astro-rust/wcslib-mirror/blob/v8.10/C/prj.c#L1420-L1439)
and have no finite pixel position. A system library built with the faster
`WCSTRIG_MACRO` option can lose that exact zero when converting to radians
and return a large finite pixel instead of flagging the row.

Finite pixels outside the image can still have valid projected coordinates. A fatal WCSLIB error
reports the operation, numeric status and library message. Strict parsing
reports the rejected card count and leaves diagnostic configuration to the host.

Pass multiple positions as a single slice. The wrapper transforms large inputs
in bounded chunks and preserves input order.

The C shim owns the WCSLIB structures and frees them when the Rust handle
is dropped. Rust validates cards and coordinates, keeps each handle on one thread
at a time, and passes separate, sized scratch arrays to C. Each thread can create
or clone its own handle. Host code must leave WCSLIB's process-wide configuration
unchanged while it is in use.

## Compare against Astropy

Run the opt-in native comparison with Astropy's WCS test data. The locked
[uv](https://docs.astral.sh/uv/) environment for Python checks uses Python 3.15.

```sh
uv run --locked cargo test --locked --test astropy -- --ignored --nocapture
```

See the [Astropy test guide](https://github.com/astro-rust/wcslib_rust/blob/main/tests/astropy/README.md)
for the projection cases, interpreter and fixture options.

## Browser check with Emscripten

The browser example uses Rust's `wasm32-unknown-emscripten` target and the
bundled WCSLIB 8.10 library. The tested browser toolchain uses Rust 1.101.0,
Emscripten 5.0.3 and Node.js 24.19.0. Use a matching [Rust and Emscripten toolchain](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-emscripten.html)
and a browser with [Wasm exception handling](https://emscripten.org/docs/porting/setjmp-longjmp.html#webassembly-exception-handling-based-setjmp-longjmp-support).
The page runs a single-threaded Rust example through Emscripten's loader. The
crate exposes a Rust API. JavaScript bindings are outside the current scope.

The script builds the bundled source, runs the example in Node and prints a
loopback server command. The page checks the analytic TAN result for 1,025
distinct positions, their inverse transforms, TAN horizon errors and the order
of valid and invalid SIN rows. It also checks both directions for a swapped-axis
alternate solution. The native integration tests exercise the same cases.

```sh
source /path/to/emsdk/emsdk_env.sh
rustup target add wasm32-unknown-emscripten
WORK_DIR="$(mktemp -d)"
bash scripts/check-browser.sh "$WORK_DIR"
```

Run the printed server command and open `http://127.0.0.1:8765/` to see the
numeric sample and pass status. Set `CARGO_TARGET_DIR` before running the script
to reuse an external Cargo build cache.

To run the integration tests under Node, use the same Wasm `setjmp`/`longjmp`
mode for the C parser and the final link.

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-"$WORK_DIR/cargo-emscripten"}"
export EMCC_CFLAGS=-sSUPPORT_LONGJMP=wasm
export CC_wasm32_unknown_emscripten=emcc AR_wasm32_unknown_emscripten=emar
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_LINKER=emcc
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUNNER=node
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="-C link-arg=-sSTACK_SIZE=1048576"
cargo test --locked --release --test transforms --target wasm32-unknown-emscripten \
  -- --test-threads=1 --skip separate_handles_can_be_constructed_and_used_on_separate_threads
```

Run the separate-thread test with the native build.

## Time the Rust wrapper

Run the TAN benchmark with bundled WCSLIB on Linux, macOS or Windows.

```sh
cargo run --locked --release --example throughput
```

## Compare against direct WCSLIB

This optional POSIX benchmark requires a system WCSLIB installation. Use
the same shared library for both programs. They time setup separately, then
forward and inverse transforms on the same TAN pixels. Direct C reuses
its arrays and makes one WCSLIB call per batch. The Rust wrapper allocates
results, checks coordinates and uses bounded chunks. Compare the last four
columns to check the sample coordinates.

```sh
pkg-config --modversion wcslib
cc -O3 benchmarks/direct.c $(pkg-config --cflags --libs wcslib) -o /tmp/wcs-direct
/tmp/wcs-direct
WCSLIB_SYSTEM_HAS_FIXES=1 cargo run --release --no-default-features --example throughput
```

## License

The wrapper, documentation, and benchmarks are available under the
[MIT](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-MIT) or
[Apache-2.0](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-APACHE)
license, at your option.

### WCSLIB distribution

WCSLIB is copyright Mark Calabretta and licensed under
[LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html). The source
crate carries the [WCSLIB 8.10 release source](https://github.com/astro-rust/wcslib-mirror/tree/v8.10)
used by the bundled build, with its licence notices. The bundled build
links WCSLIB statically, including in Wasm. Before redistributing a combined
binary, see [LGPL section 4](https://www.gnu.org/licenses/lgpl-3.0.html#section4)
for the notices and the materials needed to relink with a modified library,
or the shared library requirements for a system build.
