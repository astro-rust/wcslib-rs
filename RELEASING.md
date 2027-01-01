# Release the crates

Publish each crate's first version by hand. For later versions, push a tag `v*`
for a reviewed commit on `main`. The [release workflow](.github/workflows/release.yml)
checks the tag, runs CI and a dry run, publishes any missing versions on crates.io
and creates the GitHub release. Only the publish job uses the `release` environment.

| Crate | Content |
| --- | --- |
| `wcslib-src` | The C source of WCSLIB and its build. Published first, and only if its version is new |
| `wcslib` | The Rust API. Depends on one exact version of `wcslib-src` |

Both crates ship source code. Users need Rust and a C11 compiler. The default
build needs neither Flex nor an installed WCSLIB.

| Target | Checked in CI |
| --- | --- |
| Linux x86-64 and ARM64 (glibc), macOS ARM64, Windows x86-64 (MSVC and GNU) | Build, tests and examples |
| `wasm32-unknown-emscripten` | Build, tests in Node, example page |
| Linux x86-64 with an installed WCSLIB | Build and tests |
| Others, such as macOS x86-64, Windows ARM64, musl | Not tested |

The two crates have independent versions. Changing the packaged files or the
minimum Rust version of `wcslib-src` requires a new provider version and an updated
exact dependency in `wcslib`. Both inherit `rust-version` from the workspace.
CI runs on stable Rust. Test the stated minimum separately if it differs.

Keep the bundled WCSLIB commit reachable on the public mirror. CI checks
that the source links in both READMEs, `docs/testing.md` and
`docs/wcslib-fixes.md` name the submodule commit.

## The first release

1. [Check the repository settings](#protect-the-repository). Complete steps 1–3 of
   [Cut a release](#cut-a-release). Expect warnings for crate names missing on crates.io.
2. [Trusted Publishing](https://crates.io/docs/trusted-publishing) requires a first
   upload with an API token. Confirm your email on crates.io and create a short-lived
   token with just `publish-new` for `wcslib-src` and `wcslib`.
3. In a clean checkout of the reviewed commit with the submodule, run

   ```sh
   cargo login
   cargo publish --locked --workspace --dry-run
   ```

   Review the result before running `cargo publish --locked --workspace`.
   **This is the upload.** There is no GitHub approval step for this command.
4. Check both versions on crates.io, even after a
   [timeout](https://doc.rust-lang.org/cargo/commands/cargo-publish.html). If only
   `wcslib-src` arrived, confirm that it matches the exact dependency and the
   reviewed source and is not yanked. From the same commit, publish just the
   wrapper with `cargo publish --locked -p wcslib`.
5. Run `cargo logout` and revoke the token on crates.io, including on failure.
6. [Connect both crates](#connect-cratesio). Tag the commit you published using
   the steps below. With both versions present and matching, the publish job
   is skipped. The GitHub release needs no environment approval in this case.

## Protect the repository

Before connecting crates.io or pushing a release tag, verify the settings in GitHub.

- Check that all three [rulesets](.github/rulesets) are active. Require a pull
  request on `main` and all nine [CI jobs](.github/workflows/ci.yml). Keep the job
  names in [main.json](.github/rulesets/main.json) in sync. Restrict creation of
  `v*` tags to administrators and forbid updates and deletion.
- Require actions pinned to commit IDs and enable
  [immutable releases](https://docs.github.com/en/code-security/concepts/supply-chain-security/immutable-releases).
  GitHub locks the tag and assets. The title, notes, pre-release and latest status
  can still change.
- Restrict the [release environment](https://docs.github.com/en/actions/reference/workflows-and-actions/deployments-and-environments)
  to **tags** matching `v*`. Set the intended required reviewer and turn off
  administrator bypass. Allow self-review if that reviewer pushes the tag.

<details>
<summary>One-time setup for an unconfigured repository</summary>

Run these commands as an administrator from a checkout of `main`. They set the
current user as reviewer. Check existing settings first. Do not repeat the
`POST` commands for existing rulesets or deployment policies.

```sh
repo=repos/astro-rust/wcslib-rs

# Squash merges only. Merged branches disappear.
gh api -X PATCH $repo -F allow_squash_merge=true -F allow_merge_commit=false \
    -F allow_rebase_merge=false -F delete_branch_on_merge=true \
    -f squash_merge_commit_title=PR_TITLE -f squash_merge_commit_message=PR_BODY

# Require checks on main and restrict release tags.
for name in main tags-create tags-fixed; do
    gh api -X POST $repo/rulesets --input .github/rulesets/$name.json
done

# Actions only by commit id. Fixed release tags and assets.
gh api -X PUT $repo/actions/permissions -F enabled=true -f allowed_actions=all \
    -F sha_pinning_required=true
gh api -X PUT $repo/immutable-releases

# Restrict the publish job to v* tags and require the current user's approval.
gh api -X PUT $repo/environments/release --input - <<JSON
{"prevent_self_review": false,
 "reviewers": [{"type": "User", "id": $(gh api user --jq .id)}],
 "deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}}
JSON
gh api -X POST $repo/environments/release/deployment-branch-policies \
    -f name='v*' -f type=tag
```

In Settings → Environments → release, turn off “Allow administrators to bypass
configured protection rules”. Verify the checklist above.

</details>

## Connect crates.io

Once the environment requires approval, configure Trusted Publishing on **both**
crates. Choose GitHub, owner `astro-rust`, repository `wcslib-rs`, workflow
`release.yml`, environment `release`. Enable
[Trusted Publishing only](https://blog.rust-lang.org/2026/01/21/crates-io-development-update/#trusted-publishing-only-mode).
The publish job requests a token that expires after 30 minutes. The earlier dry
run builds the packages. The publish command uses `--no-verify`.

## Cut a release

1. Update the version of `wcslib`, the provider version and dependency if needed,
   and `CHANGELOG.md` in one pull request. Use a heading such as
   `## 0.2.0 (2027-02-01)`. Run `cargo check` to update the lock file.
2. Merge after all checks pass. Record the commit ID on `main`.
3. Run `gh workflow run release.yml --ref main -f dry-run=true`. Check the run's
   commit, warnings, list of crates to publish and release notes. Resolve any
   unexpected warnings before tagging.
4. Verify the [settings](#protect-the-repository). Tag that exact commit with
   `v` and the wrapper version. For example, with the reviewed commit checked out
   and wrapper version 0.2.0, run
   `git tag v0.2.0 && git push origin refs/tags/v0.2.0`.
5. If any publication is pending, review the tag and the list once more before
   approving **Publish on crates.io** in GitHub Actions.
6. Check both crates on crates.io, their builds on docs.rs and the GitHub release.

## When a step fails

Check what reached crates.io and GitHub before retrying. Keep existing tags fixed.

| What failed | What to do |
| --- | --- |
| Tag, version or change log | Correct the problem in a pull request and use a new version and tag |
| A transient failure before the GitHub release | Wait for any uploads to appear in the index. Re-run all jobs on the same tag so the first job checks which versions are still missing |
| GitHub release creation | Check the tag with e.g. `gh release view v0.2.0`. Re-run only if the release is missing. The workflow calls `gh release create` |
| The code or packaged files | Fix them in a pull request and publish a new version |
| Documentation on docs.rs | Read the build log. [Request a rebuild](https://docs.rs/about/builds#failures-and-rebuilds) for a transient failure. Changed sources require a new version |
| A bad version is out | Publish a correction. For a serious problem consider [yanking](https://doc.rust-lang.org/cargo/commands/cargo-yank.html). Existing lock files can still use the version. Yanking the provider prevents fresh resolution of wrappers pinned to it |
