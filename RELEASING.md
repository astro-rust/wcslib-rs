# Release the crates

There are two: `wcslib-src` with the C library, and `wcslib_rust`, which depends
on that exact version. Both have `publish = false` until a release is approved.

## Decide before the first publication

| Decision | Options |
| --- | --- |
| Name of the wrapper | `wcslib_rust`, as now. Or `wcslib`, shorter and without the language in the name, as the [API guidelines](https://rust-lang.github.io/api-guidelines/naming.html) recommend |
| Version of `wcslib-src` | `8.10.0`: only `FIXES.md` and the README tell of the fixes. `8.10.0+fixes.1`: shows them, but Cargo and crates.io treat it as `8.10.0`. A version of its own, such as `0.1.0+wcslib.8.10`: free for later fixes, but the number does not say which WCSLIB it is |
| How the READMEs name the WCSLIB source | The commit id, as now. Or a tag on the mirror, such as `v8.10-fixes.1`, which is easier to read in the READMEs |

`wcslib`, `wcslib-sys`, `wcslib-src` and `wcslib_rust` were free on crates.io on
1 January 2027. With the first two forms of the version, the next set of fixes
needs `8.10.1`, which looks like a release of WCSLIB.

## Check

1. The latest stable Rust is the `rust-version` of the workspace.
2. CI passes on the commit of the release, and the opt-in
   [system library check](CONTRIBUTING.md#build-and-test) too.
3. The submodule is at a commit of the `fixes` branch that stays reachable.
4. `CHANGELOG.md` has the version and the date instead of "unreleased".
5. The repositories that the README links to are public.
6. The archives are complete. `check-package.py` builds and tests them offline
   and runs a new program that uses them:

```sh
cargo package --locked --list -p wcslib-src
cargo package --locked --list -p wcslib_rust
uv run --locked python scripts/check-package.py
```

`wcslib-src` must contain the C and Flex sources, `FIXES.md`, `COPYING` and
`COPYING.LESSER`, because of the [LGPL](https://www.gnu.org/licenses/lgpl-3.0.html).

## Publish

Remove `publish = false` from both manifests, commit and log in with
`cargo login`. A published version cannot be changed or deleted, only yanked.

```sh
cargo publish --locked --dry-run -p wcslib-src
cargo publish --locked -p wcslib-src

# When wcslib-src is in the index:
cargo publish --locked --dry-run -p wcslib_rust
cargo publish --locked -p wcslib_rust
```

Then look at both pages on crates.io and at the links on docs.rs. Tag the commit.

Later releases can use
[trusted publishing](https://crates.io/docs/trusted-publishing) from a separate
GitHub workflow. The CI of this repository publishes nothing.
