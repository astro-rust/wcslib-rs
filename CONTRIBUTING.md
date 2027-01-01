# Contributing to `wcslib_rust`

Feedback on the design, the API and missing functions is welcome, and so are bug
reports and pull requests. The crate is experimental, so this is a good time to
say that something is awkward. [AGENTS.md](AGENTS.md) has the map of the
repository, all commands and the rules.

## Report a problem

Open an issue with a small public or synthetic header, the input, the pixel origin,
the expected and the actual output, and the result of `wcslib_rust::library()`. If
you can, add the result of another program, such as Astropy.

## Build and test

```sh
git clone --recurse-submodules https://github.com/astro-rust/wcslib_rust.git
cd wcslib_rust
cargo test --locked --workspace
```

To use the crate before it is on crates.io, name the repository in your `Cargo.toml`:

```toml
wcslib_rust = { git = "https://github.com/astro-rust/wcslib_rust" }
```

On macOS, tests with a [system library](docs/wcslib-fixes.md#use-a-system-library)
outside the default paths need
`DYLD_LIBRARY_PATH=/path/to/lib RUSTDOC="$(rustup which rustdoc)" "$(rustup which cargo)" test --locked --no-default-features`,
because the `rustup` proxies drop this variable.

## Open a pull request

1. For a larger change of the API, open an issue first. [Design](docs/design.md) has
   the decisions so far, and they can be questioned.
2. Say what changes for callers and which [checks](AGENTS.md#commands) you ran.
3. Add a test with a known position for a change of numbers, and a line to the
   [changelog](CHANGELOG.md).

## Wrap another WCSLIB function

1. Read its comment in the C header: sizes, units, status codes, what it writes.
2. Add a shim function to the `src/shim/*.c` file of the module. Map the status
   codes by their names in the C enum.
3. Declare it in the private `native` or `ffi` block of the module. Check all
   arguments in Rust, then call it.
4. Document it: what it does, "Wraps `name`.", units, `# Errors`, an example, and
   `#[doc(alias = "name")]` for the search.
5. Test it with WCSLIB's own numbers, and add it to the table "What is wrapped" in the guide.

## Defects in WCSLIB

[Why they are fixed in C](docs/wcslib-fixes.md). A fix is one commit on the
[`fixes` branch](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of the
mirror with an entry in its `FIXES.md`. Then move the submodule:

```sh
git -C wcslib-src/wcslib fetch origin
git -C wcslib-src/wcslib checkout --detach origin/fixes
cargo test --locked --workspace
git add wcslib-src/wcslib
```

Put the new commit id into `README.md`, `wcslib-src/README.md` and
`docs/wcslib-fixes.md`. Changes in the C code have the license of WCSLIB,
LGPL-3.0-or-later.

## Write a test

In this order of preference:

1. WCSLIB's own test programs in `wcslib-src/wcslib/C/test`, ported to the safe
   API, with their tolerances and expected output. Read the files through
   `tests/common`, which also accepts the line ends of a Windows checkout.
2. Analytic values.
3. [Astropy](tests/astropy/README.md), on request.

[Testing](docs/testing.md) describes what exists. Arguments of
`scripts/test-sanitizers.sh` go to `cargo test`, for example `--test combinations`.

## Front page of the documentation

`src/lib.rs` includes the README. The link targets at the end of the README lead
to docs.rs, those at the top of `src/lib.rs` to the items. Change both.
`scripts/check-readme.py` compares them.

Rust code in the README, `docs/usage.md` and the guide runs as tests. The other pages
in `docs/` have none.

## Measure the speed

```sh
cargo run --locked --release --example throughput
```

`benchmarks/direct.c` does the same work with direct calls of WCSLIB on Linux and
macOS. Link both to the same system library:

```sh
cc -O3 benchmarks/direct.c $(pkg-config --cflags --libs wcslib) -o "$TMPDIR/wcs-direct"
"$TMPDIR/wcs-direct"
WCSLIB_SYSTEM_HAS_FIXES=1 cargo run --locked --release --no-default-features --example throughput
```
