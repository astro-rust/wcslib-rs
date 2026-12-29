# wcslib_rust

Safe Rust access to [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) for two-dimensional celestial FITS images. A `Wcs` owns the initialized primary WCS of an image header and transforms batches in either direction.

## Native build

The native build requires Rust 1.88 or later, a C compiler, `pkg-config`, and
the WCSLIB development headers and shared library (8.10 or later).
WCSLIB 8.10 is tested on macOS and Linux.

On macOS, install the [Homebrew WCSLIB formula](https://formulae.brew.sh/formula/wcslib)
and `pkgconf`. On Linux, use a WCSLIB development package at 8.10 or later or
build from the [release source](https://github.com/astro-rust/wcslib-mirror/tree/v8.10).

```sh
brew install wcslib pkgconf
pkg-config --modversion wcslib
cargo test --locked
```

For a custom installation, add its `lib/pkgconfig` directory to `PKG_CONFIG_PATH` and
make the shared library visible to the runtime loader. On macOS with rustup, use
`DYLD_LIBRARY_PATH=/path/to/lib RUSTDOC="$(rustup which rustdoc)" "$(rustup which cargo)" test`
if the installation is outside the default library paths. On Linux, use the loader's
configured paths or `LD_LIBRARY_PATH`.

The [docs.rs build](https://docs.rs/about/builds) renders the API with `DOCS_RS=1`.
Running examples and doctests requires the native library.

## Transform pixels

Give `Wcs::from_fits_cards` the space-padded, 80-byte ASCII cards of a FITS image
header. For contiguous header bytes, use `Wcs::from_header_bytes`. It accepts
complete cards, including standard space padding after END. CFITSIO's
`fits_hdr2str` can supply the logical cards. Pass only the header bytes and omit
the trailing C string terminator.

This example constructs a TAN header, transforms a batch and round-trips the
two valid rows.

```rust
use wcslib_rust::{CoordinateError, PixelOrigin, Wcs};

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

    let mut wcs = Wcs::from_fits_cards(&cards)?;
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

[WCSLIB manual](https://www.atnf.csiro.au/computing/software/wcs/wcslib.pdf) ·
[Astropy core WCS methods](https://docs.astropy.org/en/stable/api/astropy.wcs.WCS.html#astropy.wcs.WCS.wcs_pix2world) ·
[Astropy high-level WCS API](https://docs.astropy.org/en/stable/wcs/wcsapi.html)

For an equatorial WCS, the Rust result is `[RA_deg, Dec_deg]` even when the
header lists latitude first or uses another angular unit. `ctype` gives the
axis types in longitude and latitude order. `radesys` gives the reference
system when applicable. Retain the header for metadata such as `EQUINOX`.

Rust reports WCSLIB row status bits in FITS axis order. Finite pixels outside
the image can still have valid projected coordinates. A fatal WCSLIB error
reports the operation, numeric status and library message. Strict parsing
reports the rejected card count and leaves diagnostic configuration to the host.

Pass multiple positions as a single slice. The wrapper transforms large inputs
in bounded chunks and preserves input order.

The supported scope is projected celestial image headers, primary WCS, and transformations within the input celestial frame. Distortions, `-TAB` tables, alternate WCS selection, higher-dimensional axes, FITS file I/O, header repair, and celestial frame conversion are outside the current API.

The C adapter owns the WCSLIB structures and frees them when the Rust handle
is dropped. Rust validates cards and coordinates, borrows the handle exclusively
during each transform, and passes separate, sized scratch arrays to C. Each thread
can create its own handle. Host code must leave WCSLIB's process-wide configuration
unchanged while it is in use.

## Compare against Astropy

With Python and Astropy installed, run the opt-in native test to compare both
transform directions with Astropy's WCS test data.

```sh
cargo test --locked --test astropy -- --ignored --nocapture
```

See `tests/astropy/README.md` for the interpreter and fixture options.

## Browser check with Emscripten

The browser example uses Rust's `wasm32-unknown-emscripten` target with a static
WCSLIB 8.10 library. The tested browser toolchain uses Rust 1.101.0,
Emscripten 5.0.3 and Node.js 24.19.0. Use a matching [Rust and Emscripten toolchain](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-emscripten.html)
and a browser with [Wasm exception handling](https://emscripten.org/docs/porting/setjmp-longjmp.html#webassembly-exception-handling-based-setjmp-longjmp-support).
The page runs a single-threaded Rust example through Emscripten's loader. The
crate exposes a Rust API. JavaScript bindings are outside the current scope.

Provide a [WCSLIB 8.10](https://github.com/astro-rust/wcslib-mirror/tree/v8.10)
source archive or a local Git checkout with the `v8.10` tag. The script builds
the C library in a fresh directory, runs the example in Node and prints a
loopback server command. The page checks the analytic TAN result for 1,025
distinct positions, their inverse transforms and the order of valid and
invalid SIN rows. The native integration tests exercise the same cases.

Run from the wrapper checkout with GNU Make and `pkg-config` installed.

```sh
source /path/to/emsdk/emsdk_env.sh
rustup target add wasm32-unknown-emscripten
WORK_DIR="$(mktemp -d)"
bash scripts/check-browser.sh /path/to/wcslib-8.10.tar.gz "$WORK_DIR"
```

Run the printed server command and open `http://127.0.0.1:8765/` to see the
numeric sample and pass status. Set `CARGO_TARGET_DIR` before running the script
to reuse an external Cargo build cache.

To run the integration tests under Node, set `PREFIX` to the static WCSLIB
prefix printed by the script. WCSLIB's C parser and the final link use the same
Wasm `setjmp`/`longjmp` mode.

```sh
PREFIX=/path/to/printed/prefix
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-"$WORK_DIR/cargo-emscripten"}"
export EMCC_CFLAGS=-sSUPPORT_LONGJMP=wasm
export PKG_CONFIG_ALLOW_CROSS_wasm32_unknown_emscripten=1
export PKG_CONFIG_PATH_wasm32_unknown_emscripten=
export PKG_CONFIG_LIBDIR_wasm32_unknown_emscripten="$PREFIX/lib/pkgconfig"
export PKG_CONFIG_SYSROOT_DIR_wasm32_unknown_emscripten=/
export CC_wasm32_unknown_emscripten=emcc AR_wasm32_unknown_emscripten=emar
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_LINKER=emcc
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUNNER=node
export CARGO_TARGET_WASM32_UNKNOWN_EMSCRIPTEN_RUSTFLAGS="-C link-arg=-sSTACK_SIZE=1048576"
cargo test --locked --release --test transforms --target wasm32-unknown-emscripten \
  -- --test-threads=1 --skip separate_handles_can_be_constructed_and_used_on_separate_threads
```

Run the separate-thread test with the native build.

## Compare against direct WCSLIB

Run from the repository root using the same shared library for C and Rust. The two programs time setup separately, then time forward and inverse transforms on the same TAN header and pixels. The C program reuses preallocated arrays and uses one WCSLIB call per batch. Rust timings include safe API costs, including output allocation, finite-coordinate checks and bounded chunks. The last four columns give the same sample from both transforms for checking agreement.

```sh
pkg-config --modversion wcslib
cc -O3 benchmarks/direct.c $(pkg-config --cflags --libs wcslib) -o /tmp/wcs-direct
/tmp/wcs-direct
cargo run --release --example throughput
```

## License

The wrapper, documentation, and benchmarks are available under the
[MIT](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-MIT) or
[Apache-2.0](https://github.com/astro-rust/wcslib_rust/blob/main/LICENSE-APACHE)
license, at your option.

### WCSLIB distribution

WCSLIB is installed separately and is licensed by Mark Calabretta under [LGPL-3.0-or-later](https://www.gnu.org/licenses/lgpl-3.0.html). For redistribution of combined binaries, consult the GNU LGPL's [Combined Works provisions](https://www.gnu.org/licenses/lgpl-3.0.html#section4) for notices, license copies and relinking or shared library requirements. The [WCSLIB release mirror](https://github.com/astro-rust/wcslib-mirror/tree/v8.10) provides the matching source and license notices for 8.10.

The local browser check links WCSLIB into its Wasm binary. For redistribution of
a static build, see [LGPL section 4(d)(0)](https://www.gnu.org/licenses/lgpl-3.0.html#section4)
for the source and application code needed to relink with a modified library.
