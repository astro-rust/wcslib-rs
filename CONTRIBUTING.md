# Contributing to `wcslib_rust`

This crate wraps WCSLIB, the C library for FITS world coordinates.
The [README](README.md) shows how to transform coordinates and explains
pixel origins, axis order and per-coordinate errors.

## Build and test

Use the latest stable Rust and a C11 compiler. The workspace shares one
`rust-version` across both packages. Clone with the pinned WCSLIB source
submodule and run the native tests.

```sh
git clone --recurse-submodules https://github.com/astro-rust/wcslib_rust.git
cd wcslib_rust
rustup update stable
cargo +stable test --locked
```

In an existing clone, run `git submodule update --init wcslib-src/wcslib`.
The default build compiles the bundled WCSLIB source. To test against an
installed WCSLIB built from the
[`fixes` branch](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of the
mirror, disable the `bundled` feature:

```sh
pkg-config --modversion wcslib
WCSLIB_SYSTEM_HAS_FIXES=1 cargo test --locked --no-default-features
```

Run `cargo run --locked --example pixel_to_sky` to convert a few TAN image
pixels to RA and Dec. The table shows how the batch reports one bad input
alongside valid results. For a timing example, run
`cargo run --locked --release --example throughput`.
Follow the [Emscripten instructions](README.md#browser-check-with-emscripten)
when changing browser support or the C build.

## Check your changes

```sh
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo doc --locked --no-deps
```

For the optional Astropy comparison and Python checks, install
[uv](https://docs.astral.sh/uv/) and use the locked Python 3.15 environment:

```sh
uv sync --locked
uv run --locked ruff check .
uv run --locked ruff format --check .
uv run --locked pyrefly check
uv run --locked cargo test --locked --test astropy -- --ignored --nocapture
```

See the [Astropy test](tests/astropy/README.md) for its input coverage and
fixture options. The normal Cargo tests run without Python.

VS Code recommends rust-analyzer, the C/C++ and Python extensions, Ruff and
Pyrefly. The workspace settings point C/C++ at the bundled headers and Python
at `.venv`. If the editor remembers an older environment, use **Python:
Select Interpreter** and choose the checkout's `.venv` after `uv sync`.

## Line coverage

Install [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov#installation)
and the LLVM tools for your Rust toolchain, then measure the native transform
tests from the checkout root.

```sh
rustup component add llvm-tools-preview
cargo llvm-cov --locked --test transforms --text
```

For a report that also includes the opt-in Astropy comparison, use the
locked Python environment and run both test targets.

```sh
uv run --locked cargo llvm-cov --locked --test transforms --test astropy --text -- --include-ignored
```

To include the C shim, use Clang and LLVM tools compatible with the LLVM
version printed by `rustc -vV`. Set `LLVM_COV` and `LLVM_PROFDATA` if you
need to select matching tools explicitly.

```sh
CC=clang CXX=clang++ uv run --locked cargo llvm-cov --locked --include-ffi \
  --test transforms --test astropy -- --include-ignored
```

[C and C++ coverage setup](https://github.com/taiki-e/cargo-llvm-cov#get-coverage-of-cc-code-linked-to-rust-librarybinary)

## Report a problem or open a pull request

Use a small public or synthetic FITS header with the input pixels or sky
coordinates, pixel origin, expected output and actual values or row errors.
Include the projection, units, Rust and WCSLIB versions, operating system
and whether you used the bundled or system library.

Describe what changes for callers and list the checks you ran. Add a focused
regression to [the transform tests](tests/transforms.rs) for numerical or
error-handling changes. For a transform fix, include a known sky position or
an independent reference alongside any round trip.

Document any public API change, including failure conditions on fallible
methods. [Rust API documentation guidelines](https://rust-lang.github.io/api-guidelines/documentation.html)

See the [release guide](RELEASING.md) for packaging and publishing.
