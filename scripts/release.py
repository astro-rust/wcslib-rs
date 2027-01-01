"""Steps of the release workflow that are more than one command.

check: is this commit ready for a release, and which crates are not on crates.io yet?
notes: print the section of this version in CHANGELOG.md.
"""

import argparse
import datetime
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
WRAPPER = "wcslib"
# Written by `cargo package`, different for each commit.
GENERATED = {".cargo_vcs_info.json", "Cargo.lock", "Cargo.toml"}


def folder(name: str) -> Path:
    return ROOT if name == WRAPPER else ROOT / name


def manifest(name: str) -> dict:
    return tomllib.loads((folder(name) / "Cargo.toml").read_text("utf-8"))["package"]


def notes(version: str) -> tuple[str, str]:
    """Return what the heading has in parentheses, and the text below it."""
    changelog = (ROOT / "CHANGELOG.md").read_text("utf-8")
    section = re.search(
        rf"^## {re.escape(version)} \((.+?)\)\n(.*?)(?=^## |\Z)",
        changelog,
        re.MULTILINE | re.DOTALL,
    )
    return (section[1], section[2].strip()) if section else ("", "")


def is_date(text: str) -> bool:
    try:
        return datetime.date.fromisoformat(text).isoformat() == text
    except ValueError:
        return False


def download(url: str) -> bytes | None:
    request = urllib.request.Request(url, headers={"User-Agent": f"{WRAPPER} release"})
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return response.read()
    except urllib.error.HTTPError as error:
        if error.code == 404:
            return None
        raise


def published(name: str) -> dict[str, bool]:
    """Map each version in the crates.io index to its yanked flag."""
    index = download(f"https://index.crates.io/{name[:2]}/{name[2:4]}/{name}")
    entries = map(json.loads, (index or b"").splitlines())
    return {entry["vers"]: entry["yanked"] for entry in entries}


def rust_version(name: str) -> str | None:
    """Ask Cargo to resolve the minimum Rust version inherited from the workspace."""
    command = ["cargo", "metadata", "--locked", "--format-version=1", "--no-deps"]
    metadata = json.loads(subprocess.check_output(command, cwd=ROOT))
    return next(p["rust_version"] for p in metadata["packages"] if p["name"] == name)


def differs_from_published(name: str, version: str) -> list[str]:
    """Files of a crate that are not as in the published version."""
    archive = download(f"https://static.crates.io/crates/{name}/{name}-{version}.crate")
    if archive is None:
        raise SystemExit(f"cannot download {name} {version}")
    listing = subprocess.check_output(
        ["cargo", "package", "--locked", "--list", "-p", name], cwd=ROOT, text=True
    )
    added = set(listing.splitlines()) - GENERATED
    different = []
    with tarfile.open(fileobj=io.BytesIO(archive)) as files:
        for member in files:
            path = member.name.partition("/")[2]
            source = files.extractfile(member)
            if source is None:
                continue
            if path == "Cargo.toml":
                package = tomllib.load(source)["package"]
                if package.get("rust-version") != rust_version(name):
                    different.append(path)
            if path in GENERATED:
                continue
            if path not in added:
                different.append(path)
                continue
            added.remove(path)
            local = folder(name) / ("Cargo.toml" if path == "Cargo.toml.orig" else path)
            if local.read_bytes() != source.read():
                different.append(path)
    return sorted([*different, *added])


def check(ref: str | None) -> None:
    version = manifest(WRAPPER)["version"]
    problems = []
    if ref and ref != f"refs/tags/v{version}":
        problems.append(f"{ref} is not the tag v{version}")
    on_main = ["git", "merge-base", "--is-ancestor", "HEAD", "origin/main"]
    if subprocess.run(on_main, cwd=ROOT, check=False).returncode:
        problems.append("the commit is not on main")
    date, text = notes(version)
    if not is_date(date) or not text:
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
        if package["version"] not in versions:
            pending.append(name)
        elif versions[package["version"]]:
            problems.append(f"{name} {package['version']} is yanked")
        elif files := differs_from_published(name, package["version"]):
            problems.append(
                f"{name} {package['version']} is published with other files: {files}"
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
