# Contributing to the crate `wcslib`

Feedback on the design, the API and missing functions is welcome, and so are bug
reports and pull requests. The crate is experimental, so this is a good time to
say that something is awkward. [AGENTS.md](AGENTS.md) has the map of the
repository, all commands and the rules.

## Report a problem

Open an issue with a small public or synthetic header, the input, the pixel origin,
the expected and the actual output, and the result of `wcslib::library()`. If
you can, add the result of another program, such as Astropy. Report a vulnerability
[in private](SECURITY.md).

## Build and test

```sh
git clone --recurse-submodules https://github.com/astro-rust/wcslib-rs.git
cd wcslib-rs
cargo test --locked --workspace
```

## Open a pull request

1. For a larger change of the API, open an issue first. [Design](docs/design.md) has
   the decisions so far, and they can be questioned.
2. Say what changes for callers and which [checks](AGENTS.md#commands) you ran.
3. Add a test with a known position for a change of numbers, and a line to the
   [changelog](CHANGELOG.md).

If a tool wrote the change, say so. You stay responsible for it.

Unless you state otherwise, your contribution is licensed as the crate is, MIT OR
Apache-2.0, without additional terms.

## Wrap another WCSLIB function

1. Read its comment in the C header: sizes, units, status codes, what it writes.
2. Add a shim function to the `src/shim/*.c` file of the module. Map the status
   codes by their names in the C enum.
3. Declare it in the private `native` or `ffi` block of the module. Check all
   arguments in Rust, then call it.
4. Document it: what it does, "Wraps `name`.", units, `# Errors`, an example, and
   `#[doc(alias = "name")]` for the search.
5. Test it with WCSLIB's own numbers, and add it to the table "What is wrapped" in the guide.

## Fixes to WCSLIB

Fixes to WCSLIB are [made in C](docs/wcslib-fixes.md). A fix is one commit on the
[`fixes` branch](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of the
mirror with an entry in its `FIXES.md`. Then move the submodule:

```sh
git -C wcslib-src/wcslib fetch origin
git -C wcslib-src/wcslib checkout --detach origin/fixes
cargo test --locked --workspace
git add wcslib-src/wcslib
```

Update the WCSLIB links in `README.md`, `wcslib-src/README.md` and
`docs/testing.md`, and the link and checkout command in `docs/wcslib-fixes.md`.
Changes in the C code have the license of WCSLIB, LGPL-3.0-or-later.

## Tests and speed

[Testing](docs/testing.md) describes what exists. Arguments of
`scripts/test-sanitizers.sh` go to `cargo test`, for example `--test combinations`.
[Performance](docs/performance.md) has the benchmarks.

To test the benchmark comparison and release checks locally, run
`uv run python -m unittest discover -s scripts -p 'test_*.py'`.

`scripts/coverage.py` needs [cargo-llvm-cov](https://github.com/taiki-e/cargo-llvm-cov),
the `rustup` component `llvm-tools`, and in `CC` a Clang with the LLVM version that
`rustc -vV` shows, on macOS the one of `brew install llvm`.

## Front page of the documentation

`src/lib.rs` includes the README. The link targets at the end of the README lead
to docs.rs, those at the top of `src/lib.rs` to the items. Change both.
`scripts/check-readme.py` compares them.

Rust code in the README, `docs/usage.md` and the guide runs as tests. The other pages
in `docs/` have none.
