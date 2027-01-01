"""Steps of the release workflow that are more than one command.

check: is this commit ready for a release, and which crates are not on crates.io yet?
notes: print the section of this version in CHANGELOG.md.
"""

import argparse
import io
import json
import os
import re
import subprocess
import tarfile
import tomllib
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PROVIDER = "wcslib-src"
WRAPPER = "wcslib_rust"
# Written by `cargo package`, different for each commit.
GENERATED = {".cargo_vcs_info.json", "Cargo.lock", "Cargo.toml"}


def manifest(name: str) -> dict:
    folder = ROOT if name == WRAPPER else ROOT / name
    return tomllib.loads((folder / "Cargo.toml").read_text("utf-8"))["package"]


def notes(version: str) -> tuple[str, str]:
    """Return what the heading has in parentheses, and the text below it."""
    changelog = (ROOT / "CHANGELOG.md").read_text("utf-8")
    section = re.search(
        rf"^## {re.escape(version)} \((.+?)\)\n(.*?)(?=^## |\Z)",
        changelog,
        re.MULTILINE | re.DOTALL,
    )
    return (section[1], section[2].strip()) if section else ("", "")


def download(url: str) -> bytes | None:
    request = urllib.request.Request(url, headers={"User-Agent": f"{WRAPPER} release"})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return response.read()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise


def published(name: str) -> set[str]:
    """Versions in the index of crates.io, without build metadata."""
    index = download(f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}")
    lines = (index or b"").splitlines()
    return {json.loads(line)["vers"].partition("+")[0] for line in lines}


def differs_from_published(name: str, version: str) -> list[str]:
    """Files of a crate that are not as in the published version."""
    archive = download(f"https://static.crates.io/crates/{name}/{name}-{version}.crate")
    if archive is None:
        raise SystemExit(f"cannot download {name} {version}")
    different = []
    with tarfile.open(fileobj=io.BytesIO(archive)) as files:
        for member in files:
            path = member.name.partition("/")[2]
            source = files.extractfile(member)
            if source is None or path in GENERATED:
                continue
            local = ROOT / name / path.replace("Cargo.toml.orig", "Cargo.toml")
            if not local.is_file() or local.read_bytes() != source.read():
                different.append(path)
    return different


def check(ref: str | None) -> None:
    version = manifest(WRAPPER)["version"]
    problems = []
    if ref and ref != f"refs/tags/v{version}":
        problems.append(f"{ref} is not the tag v{version}")
    on_main = ["git", "merge-base", "--is-ancestor", "HEAD", "origin/main"]
    if subprocess.run(on_main, cwd=ROOT, check=False).returncode:
        problems.append("the commit is not on main")
    date, text = notes(version)
    if not re.fullmatch(r"\d{4}-\d\d-\d\d", date) or not text:
        problems.append(f"CHANGELOG.md has no section '## {version} (YYYY-MM-DD)'")

    pending = []
    for name in (PROVIDER, WRAPPER):
        package = manifest(name)
        if package.get("publish") is False:
            problems.append(f"{name} has publish = false")
        versions = published(name)
        if not versions:
            problems.append(
                f"{name} is not on crates.io: publish its first version by hand"
            )
        if package["version"].partition("+")[0] not in versions:
            pending.append(name)
        elif name == PROVIDER and (
            files := differs_from_published(name, package["version"])
        ):
            problems.append(
                f"{name} needs a new version, it changed since the last: {files}"
            )

    print(f"version: {version}\nto publish: {' '.join(pending) or 'nothing'}")
    if output := os.environ.get("GITHUB_OUTPUT"):
        with open(output, "a", encoding="utf-8") as file:
            file.write(f"pending={' '.join(pending)}\n")
    for problem in problems:
        print(f"::{'error' if ref else 'warning'}::{problem}")
    # Without a ref it is a dry run, which goes on.
    if ref and problems:
        raise SystemExit(1)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("check").add_argument("--ref", help="leave out for a dry run")
    commands.add_parser("notes")
    arguments = parser.parse_args()
    if arguments.command == "check":
        check(arguments.ref)
    else:
        print(notes(manifest(WRAPPER)["version"])[1])


if __name__ == "__main__":
    main()
