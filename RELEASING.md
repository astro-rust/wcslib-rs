# Release the crates

There are two: `wcslib-src` with the C library, and `wcslib_rust`, which depends
on that exact version. Both have `publish = false` until a release is approved.

## Decide before the first publication

| Decision | Options |
| --- | --- |
| Name of the wrapper | `wcslib_rust`, as now. Or `wcslib`, shorter and without the language in the name, as the [API guidelines](https://rust-lang.github.io/api-guidelines/naming.html) recommend. It cannot change after the first publication. `wcslib_rust` also takes `wcslib-rust`, as crates.io does not distinguish `-` and `_` |
| Version of `wcslib-src` | `8.10.0`: only `FIXES.md` and the README tell of the fixes. `8.10.0+fixes.1`: shows them, but Cargo and crates.io treat it as `8.10.0`. A version of its own, such as `0.1.0+wcslib.8.10`: free for later fixes, but the number does not say which WCSLIB it is |
| How the READMEs name the WCSLIB source | The commit id, as now. Or a tag on the mirror, such as `v8.10-fixes.1`, which is easier to read in the READMEs |

`wcslib`, `wcslib-sys`, `wcslib-src` and `wcslib_rust` were free on crates.io on
1 January 2027. With the first two forms of the version, the next set of fixes
needs `8.10.1`, which looks like a release of WCSLIB.

## Prepare

1. The repository, the WCSLIB mirror and <https://astro-rust.org/wcs/> are public.
   Otherwise links in the README fail for readers.
2. The crates.io account has a verified e-mail address and a token with the
   scope `publish-new`. To add an owner with Cargo later, it also needs `change-owners`.
3. The WCSLIB commit of the submodule stays reachable. A tag on the mirror does this,
   and its name settles the last decision above:
   `git -C wcslib-src/wcslib tag <name> && git -C wcslib-src/wcslib push origin <name>`.
4. The latest stable Rust is the `rust-version` of the workspace.
5. In a pull request to `main`: remove `publish = false` from both manifests, and
   replace "unreleased" in `CHANGELOG.md` by the date.

## Check

At the commit of the release, with its submodule:

```sh
git switch main && git pull && git submodule update --init
```

1. CI passes, and the opt-in
   [system library check](CONTRIBUTING.md#build-and-test) too.
2. The archives are complete. `check-package.py` tests them offline and runs a new
   program that uses them:

```sh
cargo package --locked --workspace
cargo package --locked --list -p wcslib-src
cargo package --locked --list -p wcslib_rust
uv run --locked python scripts/check-package.py
```

`wcslib-src` must contain the C and Flex sources, `FIXES.md`, `COPYING` and
`COPYING.LESSER`, because of the [LGPL](https://www.gnu.org/licenses/lgpl-3.0.html).

## Publish

Log in with `cargo login`. A published version cannot be changed or deleted, only
yanked. `wcslib-src` comes first, because the wrapper depends on it.

```sh
cargo publish --locked --dry-run -p wcslib-src
cargo publish --locked -p wcslib-src

# When wcslib-src is in the index:
cargo publish --locked --dry-run -p wcslib_rust
cargo publish --locked -p wcslib_rust

git tag v0.1.0
git push origin v0.1.0
```

## Afterwards

1. Look at both pages on crates.io and at the links on docs.rs.
2. Add a second owner if wanted: `cargo owner --add <login> wcslib_rust`, and the
   same for `wcslib-src`. Or use the settings of the crates on crates.io.
3. Remove the paragraph on the use before crates.io from `CONTRIBUTING.md`, and
   start a new "Unreleased" section in `CHANGELOG.md`.
4. Remove the token from the computer with `cargo logout`.

Later releases can use
[trusted publishing](https://crates.io/docs/trusted-publishing) from a separate
GitHub workflow. The CI of this repository publishes nothing.
