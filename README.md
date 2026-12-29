# wcslib_rust

Safe Rust access to [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) for two-dimensional celestial FITS images. A `Wcs` owns the initialized primary WCS of an image header and transforms batches in either direction.

## Native build

Install a C compiler, `pkg-config`, and the WCSLIB development headers and shared library.
The crate requires WCSLIB 8.10 or later. The native build is tested on macOS and Linux
with 8.10.

For a custom installation, add its `lib/pkgconfig` directory to `PKG_CONFIG_PATH` and
make the shared library visible to the runtime loader. On macOS with rustup, use
`DYLD_LIBRARY_PATH=/path/to/lib RUSTDOC="$(rustup which rustdoc)" "$(rustup which cargo)" test`
if the installation is outside the default library paths. On Linux, use the loader's
configured paths or `LD_LIBRARY_PATH`.

## Browser check with Emscripten

The browser example uses Rust's `wasm32-unknown-emscripten` target with a static
WCSLIB 8.10 library. The baseline uses Rust 1.101.0, Emscripten 5.0.3 and
Node.js 24.19.0. Use a matching [Rust and Emscripten toolchain](https://doc.rust-lang.org/rustc/platform-support/wasm32-unknown-emscripten.html)
and a browser with [Wasm exception handling](https://emscripten.org/docs/porting/setjmp-longjmp.html#webassembly-exception-handling-based-setjmp-longjmp-support).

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

The local browser check links WCSLIB into its Wasm binary. For redistribution of
a static build, see [LGPL section 4(d)(0)](https://www.gnu.org/licenses/lgpl-3.0.html#section4)
for the source and application code needed to relink with a modified library.
