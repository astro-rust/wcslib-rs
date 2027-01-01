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

Both crates have versions of their own, which start at 0.1.0. Their descriptions and
the READMEs name the bundled WCSLIB version. Any change in `wcslib-src` needs a new
version of it.

Still to decide: whether the READMEs name the WCSLIB source by its commit id, as now, or
by a tag of the mirror. Recommended is the commit id, because `scripts/check-readme.py`
compares it with the submodule.

CI uses the latest stable Rust, which is the `rust-version` of the crates today. When the
next Rust is out, raise `rust-version` with it, or CI no longer proves the stated minimum.

## The first release

crates.io gives a name to whoever publishes it first. So both crates are published
**before** the repository becomes public, and the repository follows within minutes.
Until then, links from crates.io to the repository fail. crates.io accepts the first
version of a crate only [with a token](https://crates.io/docs/trusted-publishing), not
from the workflow.

| Order | Step | Repository |
| --- | --- | --- |
| 1 | [Prepare](#1-prepare) | private |
| 2 | [Publish both crates by hand](#2-publish-by-hand) | private |
| 3 | Make the repository public, at once | public |
| 4 | [Protect it](#4-protect-the-repository). GitHub refuses rulesets and approvals before | public |
| 5 | [Connect crates.io with the workflow](#5-connect-cratesio), only when the environment `release` is protected | public |
| 6 | Tag the published commit `v0.1.0`, see [step 4 below](#cut-a-release). The workflow finds both versions on crates.io, compares their files with the commit, publishes nothing and creates the GitHub release | public |

### 1. Prepare

- Do steps 1 to 3 of [Cut a release](#cut-a-release) for version 0.1.0. In the same pull
  request, remove `publish = false` from both manifests, and from `CONTRIBUTING.md` how
  to use the crate before it is on crates.io. The trial run may only warn that the
  crates are not on crates.io.
- Tag the WCSLIB commit of the submodule, so that it stays reachable:

  ```sh
  git -C wcslib-src/wcslib tag v8.10-fixes.1
  git -C wcslib-src/wcslib push origin v8.10-fixes.1
  ```

### 2. Publish by hand

1. On crates.io, confirm your e-mail address. Create a token with the scope
   `publish-new` only, for these two crate names, that expires the next day.
2. In a clean checkout of `main`, with the submodule, at the commit that will get the tag:

   ```sh
   cargo login
   cargo publish --locked --workspace --dry-run
   cargo publish --locked --workspace
   cargo logout
   ```

   If only `wcslib-src` was published, do not repeat the command. Run
   `cargo publish --locked -p wcslib_rust`.
3. Revoke the token on crates.io.
4. Make the repository public, at once:

   ```sh
   gh repo edit astro-rust/wcslib-rs --visibility public \
       --accept-visibility-change-consequences
   ```

### 4. Protect the repository

Run this as an administrator of the repository, in a checkout of `main`:

```sh
repo=repos/astro-rust/wcslib-rs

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

### 5. Connect crates.io

For **each** of the two crates: Settings, Trusted Publishing, Add, GitHub. Owner
`astro-rust`, repository `wcslib-rs`, workflow `release.yml`, environment `release`. Then
turn on "Require trusted publishing for all new versions".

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

A published version can never be replaced or deleted, only yanked. The emergency
exit is to delete the whole crate, which gives up its name. The
[policy](https://crates.io/policies) allows it if "the crate has been published for less
than 72 hours", later only for crates with one owner, few downloads and no dependents.
In practice, a crate that another one depends on cannot be deleted at all: delete the
wrapper before `wcslib-src`.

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
| A commit that is not reviewed or tested | The tag must be on `main`, and CI runs again on this commit. Both checks come from the tagged commit itself, which could change them. The real barriers are the two in the row above |
| A dependency that reads the token | The publish job compiles nothing. Another job without permissions does this before |
| A changed action | Each is pinned by its commit id |
| A release that changes later | Immutable releases and fixed tags. Only title and text of a release can still be edited |
