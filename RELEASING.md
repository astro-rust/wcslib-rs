# Release the crates

## Verify a clean checkout

Use the latest stable Rust. Confirm the shared workspace `rust-version`
matches that release and check the metadata in both manifests. The `wcslib-src` version
identifies the pinned WCSLIB release, and `wcslib_rust` depends on that exact
version. Confirm both crate names are available before a first publication.
Keep `publish = false` until the release is approved. See
[Publishing on crates.io](https://doc.rust-lang.org/cargo/reference/publishing.html).

If the submodule has `wcslib/FIXES.md`, the bundled source is that release plus
the listed fixes. How the version identifies it is an open decision: plain
`8.10.0`, where only `FIXES.md` and the README state the fixes, or
`8.10.0+fixes.1`, which shows them but counts as `8.10.0` for Cargo and
crates.io. In both cases a later set of fixes needs `8.10.1`, which can look
like a WCSLIB release.

The default feature bundles the WCSLIB sources selected by the submodule
commit. Use that build for repeatable release tests. The system-library check
is separate. It needs matching installed headers and library and should record
the version from `pkg-config --modversion wcslib`. Confirm that native CI,
the opt-in Astropy check, and the docs build pass.

```sh
git submodule update --init
cargo fetch --locked
cargo package --locked --list -p wcslib-src
cargo package --locked --list -p wcslib_rust
uv run --locked python scripts/check-package.py
```

Check the lists and sizes. The provider archive carries the WCSLIB source,
Flex inputs and GPL and LGPL notices. The wrapper carries the Rust API and its
MIT and Apache-2.0 notices. The smoke check extracts both archives and runs a
fresh Rust consumer offline with their locked dependencies. It leaves the
checkout's manifests and lockfile intact. Keep the matching source and
relinking provisions in view when distributing combined binaries.
[Cargo package](https://doc.rust-lang.org/cargo/commands/cargo-package.html) ·
[LGPL combined works](https://www.gnu.org/licenses/lgpl-3.0.html#section4)

## First publication

On the reviewed release commit, enable publishing in both manifests. Use a
local crates.io account and enter the token at the `cargo login` prompt.
Release the provider first and wait until the exact version is available on
crates.io before releasing the wrapper.

```sh
cargo publish --locked --dry-run -p wcslib-src
cargo publish --locked -p wcslib-src

# After the provider reaches the index
cargo publish --locked --dry-run -p wcslib_rust
cargo publish --locked -p wcslib_rust
```

Confirm the two crate pages and the docs.rs render. A crate version is
immutable after publication. [Cargo publish](https://doc.rust-lang.org/cargo/commands/cargo-publish.html)

## Trusted Publishing later

After the first manual releases, each crate owner can configure a trusted
publisher on crates.io for a designated GitHub repository, workflow and
reviewed environment. Use a separate, explicitly triggered release job with
short-lived OIDC authentication. This repository's CI only checks builds and
packages. [Trusted Publishing announcement](https://blog.rust-lang.org/2025/07/11/crates-io-development-update-2025-07/) ·
[Trusted Publishing settings](https://crates.io/docs/trusted-publishing)
