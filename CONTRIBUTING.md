# Contributing to `wcslib_rust`

This crate is a safe wrapper of the whole C library WCSLIB. The coordinate
mathematics stays in WCSLIB, and `src/image.rs` derives quantities from its
results. The [README](README.md) has the conventions, the guide in `src/guide.rs`
has the common tasks.

## Build and test

You need the latest stable Rust and a C11 compiler.

```sh
git clone --recurse-submodules https://github.com/astro-rust/wcslib_rust.git
cd wcslib_rust
cargo test --locked --workspace
```

In an existing clone, run `git submodule update --init`.

To use the crate before it is on crates.io, name the repository in your `Cargo.toml`:

```toml
wcslib_rust = { git = "https://github.com/astro-rust/wcslib_rust" }
```

| Check | Command |
| --- | --- |
| Format | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --locked --workspace --all-targets -- -D warnings` |
| Links and commit id of the README, after building the documentation | `uv run --locked python scripts/check-readme.py` |
| Documentation, as on docs.rs | `DOCS_RS=1 RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` |
| An example | `cargo run --locked --example pixel_to_sky` |
| Rust declarations against the C prototypes | `uv run --locked python scripts/check-shim.py` |
| Against Astropy | `uv run --locked cargo test --locked --test 'astropy*' -- --ignored` |
| Archives for crates.io, with everything committed | `uv run --locked python scripts/check-package.py` |
| Python code | `uv run --locked ruff check`, `ruff format --check`, `pyrefly check` |
| Browser and Node | `bash scripts/check-browser.sh "$(mktemp -d)"`, with Emscripten and the target `wasm32-unknown-emscripten` |
| Memory errors, leaks and undefined behavior in the C code | `bash scripts/test-sanitizers.sh`, see [below](#run-the-tests-under-sanitizers) |
| System library | `cargo test --locked --no-default-features`, see the [README](README.md#system-library) |

[uv](https://docs.astral.sh/uv/) installs the locked Python environment with
Astropy. The [Astropy tests](tests/astropy/README.md) have more options. CI runs
all checks except the last one.

On macOS, a library outside the default paths needs
`DYLD_LIBRARY_PATH=/path/to/lib RUSTDOC="$(rustup which rustdoc)" "$(rustup which cargo)" test --locked --no-default-features`,
because the `rustup` proxies drop this variable.

## Architecture

```text
Wcs, CelestialWcs, Projection, ...   src/*.rs       safe types, checks of all input
private extern "C" blocks            src/*.rs       opaque pointers and numbers
C shim                               src/shim/*.c   compiled against WCSLIB's headers
WCSLIB 8.10 with fixes               wcslib-src     or an installed library
```

| Topic | Decision |
| --- | --- |
| C shim | Rust declares no struct of WCSLIB. Small C functions read and write the members. WCSLIB adds members between releases, and a shim that is compiled with the real headers fits each of them, without bindgen |
| Two states, two types | [`WcsParams`](src/params.rs) has keyword values that can change. `into_wcs` runs `wcsset` and gives a [`Wcs`](src/wcs.rs), which is always set up. Its keywords have no setters; a few operations change it as a whole. `into_params` goes back |
| Ownership | One C struct on the heap for each Rust value, freed in `Drop`, never moved or shared. `Clone` is WCSLIB's deep copy |
| Threads | `Send`, not `Sync`. Transforms take `&self`, although WCSLIB writes to scratch members. No Rust reference may point to those |
| Errors | One `Error` for a failed call, with WCSLIB's function, status and message. One `Status` per row for bad coordinates. No panic for any input, no output to the terminal |
| Process-wide state | `ffi::init` turns on error messages. Text that WCSLIB prints is captured under a lock. Functions that change defaults of the process are not wrapped |
| `unsafe` | Only in the `extern` blocks and their direct callers, with a `SAFETY` comment. Rust checks lengths and ranges before each call |

### Wrap another WCSLIB function

1. Read its comment in the C header: sizes, units, status codes, what it writes.
2. Add a shim function to the `src/shim/*.c` file of the module. Map the status
   codes by their names in the C enum.
3. Declare it in the private `native` or `ffi` block of the module. Check all
   arguments in Rust, then call it.
4. Document it: what it does, "Wraps `name`.", units, `# Errors`, an example, and
   `#[doc(alias = "name")]` for the search.
5. Test it with WCSLIB's own numbers, and add it to the table "What is wrapped" in the guide.

### Defects in WCSLIB

Fix them in C, never around them in Rust. A fix is one commit on the
[`fixes` branch](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of the
mirror with an entry in its `FIXES.md`. Then move the submodule:

```sh
git -C wcslib-src/wcslib fetch origin
git -C wcslib-src/wcslib checkout --detach origin/fixes
cargo test --locked --workspace
git add wcslib-src/wcslib
```

Put the new commit id into `README.md` and `wcslib-src/README.md`.

### Tests

In this order of preference:

1. WCSLIB's own test programs in `wcslib-src/wcslib/C/test`, ported to the safe
   API, with their tolerances and expected output. Read the files through
   `tests/common`, which also accepts the line ends of a Windows checkout.
2. Analytic values.
3. Astropy, on request. It also calls WCSLIB, so it checks the wrapper and not
   the mathematics.

Choose a tolerance before the first comparison. Do not loosen it to pass.

## Front page of the documentation

`src/lib.rs` includes the README. The link targets at the end of the README lead
to docs.rs, those at the top of `src/lib.rs` to the items. Change both.
`scripts/check-readme.py` compares them.

## Measure the speed

```sh
python3 scripts/benchmark.py
```

This compares the wrapper with direct calls of WCSLIB. The results are in
[docs/performance.md](docs/performance.md).

## Measure the coverage

```sh
CC=/path/to/clang python3 scripts/coverage.py
```

This prints the lines and functions that the tests run in the Rust code, the C
shim and WCSLIB. Add `--html` for a report by line. It needs
[cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov) and a Clang with the
LLVM version that `rustc -vV` shows, on macOS the one of `brew install llvm`.

## Run the tests under sanitizers

```sh
bash scripts/test-sanitizers.sh
```

This compiles WCSLIB and the shim with AddressSanitizer and
UndefinedBehaviorSanitizer and runs all tests and documentation examples against
them. Any report ends the test program. It needs Clang on Linux or macOS and
stable Rust. Memory leaks are found on Linux only. Further arguments go to
`cargo test`, for example `--test combinations`. The build has its own directory,
`target/sanitizers`.

The Rust code is not instrumented. Its calls of the C code are covered, because
memory errors and leaks show up in the C functions and in the shared allocator.

## Report a problem or open a pull request

Send a small public or synthetic header with the input, the pixel origin, the
expected and the actual output, and the result of `wcslib_rust::library()`.

In a pull request, say what changes for callers and which checks you ran. Add a
test with a known position for a change of numbers, and a line to the
[changelog](CHANGELOG.md). The [release guide](RELEASING.md) covers packages.
