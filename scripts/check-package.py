"""Test the actual Cargo archives offline and build a consumer against them."""

import json
import os
import shutil
import subprocess
import tarfile
import tempfile
import tomllib
from pathlib import Path

PROVIDER = "wcslib-src"
WRAPPER = "wcslib_rust"


def require_clean_checkout(root: Path) -> None:
    status = subprocess.check_output(
        ["git", "status", "--porcelain", "-uall", "--ignore-submodules=none"],
        cwd=root,
        text=True,
    )
    if status:
        raise SystemExit(f"Package checks require a clean checkout:\n{status}")
    submodules = subprocess.check_output(
        ["git", "submodule", "status", "--recursive"], cwd=root, text=True
    ).splitlines()
    if not submodules or any(not line.startswith(" ") for line in submodules):
        raise SystemExit("Check out the recorded submodule commits first.")


def package(root: Path, target: Path, name: str, *options: str) -> Path:
    subprocess.run(
        [
            "cargo",
            "package",
            "--offline",
            "--no-verify",
            "--target-dir",
            target,
            "-p",
            name,
            *options,
        ],
        cwd=root,
        check=True,
    )
    (archive,) = (target / "package").glob(f"{name}-*.crate")
    return archive


def unpack(archive: Path, destination: Path) -> Path:
    with tarfile.open(archive) as source:
        source.extractall(destination, filter="data")
    return destination / archive.stem


def package_pair(root: Path, scratch: Path) -> tuple[Path, Path]:
    require_clean_checkout(root)
    target = scratch / "target"
    archives = scratch / "archives"
    provider = unpack(package(root, target, PROVIDER, "--locked"), archives)
    fixes = ("FIXES.md",) if (root / PROVIDER / "wcslib/FIXES.md").is_file() else ()
    required = (
        *fixes,
        "COPYING",
        "COPYING.LESSER",
        "C/fitshdr.l",
        "C/wcsbth.l",
        "C/wcspih.l",
        "C/wcsulex.l",
        "C/wcsutrn.l",
        "C/flexed/fitshdr.c",
        "C/flexed/wcsbth.c",
        "C/flexed/wcspih.c",
        "C/flexed/wcsulex.c",
        "C/flexed/wcsutrn.c",
        "C/test/pih.keyrec",
    )
    for name in required:
        if not (provider / "wcslib" / name).is_file():
            raise ValueError(f"{PROVIDER} archive is missing {name}")

    # Registry patching can add a lock entry before packaging. Use a disposable
    # source tree so both publish guards and the checkout lock stay untouched.
    checkout = scratch / "checkout"
    snapshot = scratch / "checkout.tar"
    subprocess.run(["git", "archive", "-o", snapshot, "HEAD"], cwd=root, check=True)
    with tarfile.open(snapshot) as source:
        source.extractall(checkout, filter="data")
    shutil.copytree(provider, checkout / PROVIDER, dirs_exist_ok=True)
    patch = f"patch.crates-io.{PROVIDER}.path={json.dumps(provider.as_posix())}"
    wrapper = unpack(package(checkout, target, WRAPPER, "--config", patch), archives)
    if (wrapper / PROVIDER).exists():
        raise ValueError(f"{WRAPPER} archive unexpectedly contains {PROVIDER}")

    original_lock = tomllib.loads((root / "Cargo.lock").read_text())
    archive_lock = tomllib.loads((wrapper / "Cargo.lock").read_text())
    if original_lock["package"] != archive_lock["package"]:
        raise ValueError("archive changed the workspace dependency pins")
    for archive in sorted((target / "package").glob("*.crate")):
        print(f"{archive.name}: {archive.stat().st_size:,} bytes")
    return wrapper, provider


def consumer(wrapper: Path, provider: Path, root: Path) -> Path:
    wrapper_path = json.dumps(wrapper.as_posix())
    provider_path = json.dumps(provider.as_posix())
    root.mkdir()
    (root / "Cargo.toml").write_text(
        f"""[package]
name = "wcslib-package-check"
edition = "2024"
version = "0.0.0"
publish = false

[dependencies]
{WRAPPER} = {{ path = {wrapper_path} }}

[patch.crates-io]
{PROVIDER} = {{ path = {provider_path} }}
"""
    )
    lock = (wrapper / "Cargo.lock").read_text()
    (root / "Cargo.lock").write_text(
        lock
        + f"""
[[package]]
name = "wcslib-package-check"
version = "0.0.0"
dependencies = ["{WRAPPER}"]
"""
    )
    shutil.copy(wrapper / "examples/tan.hdr", root)
    (root / "src").mkdir()
    (root / "src/main.rs").write_text(
        """use wcslib_rust::{PixelOrigin, CelestialWcs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cards = include_str!("../tan.hdr").lines().flat_map(|line| {
        let mut card = [b' '; 80];
        card[..line.len()].copy_from_slice(line.as_bytes());
        card
    });
    let header = cards.collect::<Vec<_>>();
    let wcs = CelestialWcs::from_header_bytes(&header)?;
    let [ra, dec] = wcs.pixel_to_world(&[[128.5, 128.5]], PixelOrigin::FitsOneBased)?[0]?;
    assert!((ra - 83.0).abs() < 1e-10 && (dec - 22.0).abs() < 1e-10);
    Ok(())
}
"""
    )
    return root


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="wcslib-package-") as directory:
        scratch = Path(directory)
        wrapper, provider = package_pair(Path.cwd(), scratch)
        patch = f"patch.crates-io.{PROVIDER}.path={json.dumps(provider.as_posix())}"
        # A patched path is not in the lock file of the archive.
        test = ["cargo", "test", "--offline", "--config", patch]
        environment = os.environ | {"CARGO_TARGET_DIR": str(scratch / "build")}
        subprocess.run(test, cwd=wrapper, env=environment, check=True)
        root = consumer(wrapper, provider, scratch / "consumer")
        subprocess.run(["cargo", "run", "--offline", "--locked"], cwd=root, check=True)


if __name__ == "__main__":
    main()
