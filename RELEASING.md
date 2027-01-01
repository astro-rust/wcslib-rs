# Release the crates

A tag `v*` on `main` starts the [release workflow](.github/workflows/release.yml).
It tests the commit, waits for an approval, publishes both crates on crates.io and
creates the GitHub release. There is no crates.io token in the repository.

| Crate | Content |
| --- | --- |
| `wcslib-src` | The C source of WCSLIB and its build. Published first, and only if its version is new |
| `wcslib_rust` | The Rust API. Depends on one exact version of `wcslib-src` |

**What users get:** source code only. Cargo compiles it on their machine, which needs
Rust and a C11 compiler. By default it needs neither Flex nor an installed WCSLIB.

| Target | Proven by CI, for each change |
| --- | --- |
| Linux x86-64 and ARM64 (glibc), macOS ARM64, Windows x86-64 (MSVC and GNU) | Build, all tests, examples |
| `wasm32-unknown-emscripten` | Build, tests in Node, example page |
| Linux x86-64 with an installed WCSLIB | Build, all tests |
| Others, such as macOS x86-64, Windows ARM64, musl | Not tested |

## Decide before the first release

| Decision | Recommendation | Reason | Alternative |
| --- | --- | --- | --- |
| Name of the wrapper. It cannot change later | `wcslib` | The [API guidelines](https://rust-lang.github.io/api-guidelines/naming.html) advise against `rust` in a crate name | `wcslib_rust`, as now. It also takes `wcslib-rust` |
| Version of `wcslib-src` | `0.1.0+wcslib.8.10` | Each set of fixes can have a new number, and the text after `+` names the WCSLIB release. Cargo ignores that text when it compares | `8.10.0`, as now. The next fixes need `8.10.1`, which looks like a release of WCSLIB |
| How the READMEs name the WCSLIB source | The commit id, as now | `scripts/check-readme.py` compares it with the submodule | A tag on the mirror, easier to read |

Other crates with C source number themselves in the recommended way:
[`openssl-src`](https://crates.io/crates/openssl-src) `400.1.1+4.1.1`,
[`curl-sys`](https://crates.io/crates/curl-sys) `0.4.91+curl-8.22.0`,
[`zstd-sys`](https://crates.io/crates/zstd-sys) `2.2.1+zstd.1.6.0`.
The names `wcslib`, `wcslib-sys`, `wcslib-src` and `wcslib_rust` were free on
1 January 2027.

## Set up once

The repository and <https://astro-rust.org/wcs/> must be public first. Otherwise links
in the README fail, and GitHub refuses the rulesets and the approval.

### GitHub

Run this as an administrator of the repository, in a checkout of `main`:

```sh
repo=repos/astro-rust/wcslib_rust

# Squash merges only. Merged branches disappear.
gh api -X PATCH $repo -F allow_squash_merge=true -F allow_merge_commit=false \
    -F allow_rebase_merge=false -F delete_branch_on_merge=true \
    -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY

# main: pull requests with passed checks. Tags v*: made by administrators, never changed.
for name in main tags-create tags-fixed; do
    gh api -X POST $repo/rulesets --input .github/rulesets/$name.json
done

# Actions only by commit id. Releases that cannot be changed.
gh api -X PUT $repo/actions/permissions -F enabled=true -f allowed_actions=all \
    -F sha_pinning_required=true
gh api -X PUT $repo/immutable-releases

# The environment of the publish job: only for tags v*, and only with your approval.
gh api -X PUT $repo/environments/release --input - <<JSON
{"prevent_self_review": false,
 "reviewers": [{"type": "User", "id": $(gh api user --jq .id)}],
 "deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}}
JSON
gh api -X POST $repo/environments/release/deployment-branch-policies \
    -f name='v*' -f type=tag
```

Then open the environment under Settings, Environments, and turn off "Allow
administrators to bypass configured protection rules". A job renamed in
`ci.yml` needs its new name in the ruleset, or pull requests wait forever.

### WCSLIB mirror

The commit of the submodule has to stay reachable. A tag does this:

```sh
git -C wcslib-src/wcslib tag v8.10-fixes.1
git -C wcslib-src/wcslib push origin v8.10-fixes.1
```

### crates.io, with the first version

crates.io accepts the first version of a crate only
[with a token](https://crates.io/docs/trusted-publishing), not from the workflow.

1. Do steps 1 to 3 [below](#cut-a-release) for version 0.1.0. In the same pull request,
   remove `publish = false` from both manifests, and from `CONTRIBUTING.md` how to use
   the crate before it is on crates.io. The trial run may only warn that the crates
   are not on crates.io.
2. On crates.io, confirm your e-mail address. Create a token that expires after one
   day, with the scope `publish-new` only.
3. In a clean checkout of `main`, with the submodule:

   ```sh
   cargo login
   cargo publish --locked --workspace
   cargo logout
   ```

4. Revoke the token on crates.io.
5. For **each** of the two crates: Settings, Trusted Publishing, Add, GitHub. Owner
   `astro-rust`, repository `wcslib_rust`, workflow `release.yml`, environment
   `release`. Then turn on "Require trusted publishing for all new versions".
6. Go on with step 4 below, on the same commit. The workflow finds both versions on
   crates.io, publishes nothing and creates the GitHub release.

## Cut a release

1. Open a pull request with these changes:
   - `Cargo.toml`: the new `version`. Then run `cargo check` for the lock file.
   - `CHANGELOG.md`: version and date as heading of the section, `## 0.2.0 (2027-02-01)`.
   - If anything in `wcslib-src` changed: also its version, and the same number in the
     dependency of the wrapper.
2. Merge it when the checks pass.
3. Try it without publishing: `gh workflow run release.yml --ref main`. Warnings of the
   first job are errors in a release. Read the text of the GitHub release there, too.
4. Tag the merged commit:

   ```sh
   git switch main && git pull
   git tag v0.2.0 && git push origin v0.2.0
   ```

5. Wait for the e-mail of GitHub, and approve the job "Publish on crates.io". **This is
   the last moment to stop.**
6. Look at both crates on crates.io, at docs.rs and at the GitHub release.

## When a step fails

A published version can never be changed or deleted, only yanked.

| What failed | What to do |
| --- | --- |
| The first job: tag, version or change log | Nothing is published. Correct it in a pull request and take the next version. To use the same tag again, turn off the ruleset "release tags never change", delete the tag, and turn the ruleset on again |
| Any later job, for a reason outside the code | "Re-run all jobs" on the page of the run. The first job leaves out what is already on crates.io, also when only `wcslib-src` got there |
| Any later job, because of the code | Correct it in a pull request and take the next version |
| The documentation on docs.rs | Read the build log there. It builds with Rust nightly, without network. A correction needs a new version |
| A bad version is out | `cargo yank --version 0.2.0 wcslib_rust`, then release a correction. Programs with a lock file keep the yanked version. To use `cargo yank`, you need a token with the scope `yank` |

## How it is protected

| Risk | Protection |
| --- | --- |
| A stolen token | None is stored. crates.io gives the publish job a token for 30 minutes, for this repository, workflow file and environment only |
| Someone else pushes a tag | Only administrators create tags `v*`, and the environment waits for the approval |
| A commit that is not reviewed or tested | The tag must be on `main`, and CI runs again on this commit |
| A dependency that reads the token | The publish job compiles nothing. Another job without permissions does this before |
| A changed action | Each is pinned by its commit id |
| A release that changes later | Immutable releases and fixed tags |
