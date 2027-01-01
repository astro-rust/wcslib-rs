# Work in this repository

For coding agents and new contributors. What the crate is: [README](README.md).
Why it is built this way: [design](docs/design.md). How to do common changes and how
to propose them: [CONTRIBUTING](CONTRIBUTING.md).

## What is where

| Path | Content |
| --- | --- |
| `src/lib.rs` | Front page of the documentation (it includes the README), list of modules |
| `src/wcs.rs`, `src/params.rs`, `src/celestial_wcs.rs` | The main types `Wcs`, `WcsParams`, `CelestialWcs` |
| `src/header.rs`, `src/header/` | Read and write headers |
| `src/<module>.rs` | One module for each part of WCSLIB, such as `projection`, `spectral`, `tabular`. Its first lines name the C header |
| `src/image.rs` | Quantities derived from WCSLIB's results |
| `src/guide.rs` | The guide: an example per task, tables for users of Astropy and C, what is wrapped |
| `src/ffi.rs` | Helpers for calls of C: initialization, captured output |
| `src/shim/*.c` | C functions between Rust and WCSLIB's structs |
| `wcslib-src/` | The crate that compiles or finds WCSLIB |
| `wcslib-src/wcslib/` | WCSLIB with fixes, a Git submodule. Do not edit it here |
| `tests/` | Integration tests. `tests/common` reads WCSLIB's test files |
| `tests/astropy/`, `tests/astropy_*.rs` | Comparisons with Astropy, on request |
| `examples/`, `benchmarks/` | Programs to run, and the same work in C |
| `validation/` | Comparison with a second implementation |
| `scripts/` | Checks that CI runs, coverage and benchmark |
| `docs/` | Usage, design, testing and more. Start with [docs/README.md](docs/README.md) |
| `.github/workflows/` | CI |

## Commands

First: `git submodule update --init`. You need the latest stable Rust, a C11
compiler, and [uv](https://docs.astral.sh/uv/) for the Python checks.

| Task | Command |
| --- | --- |
| Build and test, with the examples in the documentation | `cargo test --locked --workspace` |
| One test file | `cargo test --locked --test header` |
| One example | `cargo run --locked --example pixel_to_sky` |
| Format | `cargo fmt --all -- --check` |
| Lint | `cargo clippy --locked --workspace --all-targets -- -D warnings` |
| Documentation, as on docs.rs | `DOCS_RS=1 RUSTDOCFLAGS="-D warnings" cargo doc --locked --workspace --no-deps` |
| Links and WCSLIB commit of the README, after the documentation | `uv run --locked python scripts/check-readme.py` |
| Rust declarations against the C prototypes | `uv run --locked python scripts/check-shim.py` |
| Comparison with Astropy | `uv run --locked cargo test --locked --test 'astropy*' -- --ignored` |
| Comparison with a second implementation, see [validation](docs/validation.md) | `uv run --locked python validation/compare.py` |
| Packages for crates.io, with everything committed | `uv run --locked python scripts/check-package.py` |
| Python code | `uv run --locked ruff check && uv run --locked ruff format --check && uv run --locked pyrefly check` |
| Sanitizers, with Clang on Linux or macOS | `bash scripts/test-sanitizers.sh` |
| Node and browser, with Emscripten | `bash scripts/check-browser.sh "$(mktemp -d)"` |
| System library, [set up](docs/wcslib-fixes.md#use-a-system-library) first | `cargo test --locked --no-default-features` |
| Coverage of Rust, the C shim and WCSLIB, see [testing](docs/testing.md#coverage) | `CC=clang uv run python scripts/coverage.py` |
| Speed against direct calls of C, see [performance](docs/performance.md) | `uv run python scripts/benchmark.py` (add `--check` to compare results without timing) |

CI runs all of them except coverage and speed. Before a pull request, run the tests,
format, lint and documentation, and the checks of what you changed.

## Rules

| Rule | Reason |
| --- | --- |
| Rust declares no struct of WCSLIB. Add a function to the shim | The layout changes between releases |
| Fixes to WCSLIB are made in C, on the [`fixes` branch](docs/wcslib-fixes.md), never around it in Rust | Everybody who uses WCSLIB can get the fix |
| A test compares with something independent: WCSLIB's expected output, a value from the papers or from analysis, Astropy | A value copied from the output of this crate proves nothing |
| Choose a tolerance before the first comparison. Do not loosen it to pass | A loosened test hides the defect |
| `unsafe` only in the `extern` blocks and their direct callers, with a true `SAFETY` comment. Check lengths and ranges in Rust before the call | C does not check them |
| Invalid input is an `Error` or a row `Status`. No panic, no silent default, no output to the terminal | The caller decides what to do |
| Every public item has documentation: what it does, units, `# Errors`, and the C name as `#[doc(alias)]` | Users search for the C name |
| All text is public: code, comments, commit messages. No private paths or data, and no claim that a command or a public source does not show | The repository is for everybody |

## Do not

- Edit files in `wcslib-src/wcslib`, or move the submodule to a commit that is not
  on the public branch `fixes`.
- Publish a crate, push a tag or change a version. See [RELEASING](RELEASING.md).
- Add a dependency without asking first.
- Copy papers into the repository. Link them.
