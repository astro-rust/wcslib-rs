"""Release retries against a local Cargo package and a simulated registry."""

import io
import os
import subprocess
import unittest
from contextlib import redirect_stdout
from pathlib import Path
from tempfile import TemporaryDirectory
from unittest.mock import patch

import release


class Retry(unittest.TestCase):
    def test_package_contents(self) -> None:
        with TemporaryDirectory() as directory:
            root = Path(directory)
            workspace = root / "Cargo.toml"
            workspace.write_text(
                '[workspace]\nresolver = "3"\nmembers = ["wcslib-src"]\n'
                '[workspace.package]\nrust-version = "1.85"\n',
                encoding="utf-8",
            )
            provider = root / "wcslib-src"
            (provider / "src").mkdir(parents=True)
            (provider / "src/lib.rs").touch()
            (provider / "src/old.rs").touch()
            manifest = provider / "Cargo.toml"
            manifest.write_text(
                '[package]\nname = "wcslib-src"\nversion = "1.0.0"\nedition = "2024"\n'
                'description = "Fixture"\nlicense = "MIT"\nrepository = "https://example.com"\n'
                'rust-version.workspace = true\ninclude = ["src/**", "examples/**"]\n',
                encoding="utf-8",
            )
            subprocess.run(
                [
                    "cargo",
                    "package",
                    "--offline",
                    "--no-verify",
                    "--target-dir",
                    "target",
                ],
                cwd=root,
                check=True,
                capture_output=True,
            )
            archive = (root / "target/package/wcslib-src-1.0.0.crate").read_bytes()
            with (
                patch.object(release, "ROOT", root),
                patch.object(release, "download", return_value=archive),
            ):
                (provider / "unrelated.txt").touch()
                self.assertEqual(
                    release.differs_from_published("wcslib-src", "1.0.0"), []
                )
                original = workspace.read_text("utf-8")
                workspace.write_text(original.replace("1.85", "1.86"), encoding="utf-8")
                with self.subTest("inherited rust-version"):
                    self.assertEqual(
                        release.differs_from_published("wcslib-src", "1.0.0"),
                        ["Cargo.toml"],
                    )
                workspace.write_text(original, encoding="utf-8")
                (provider / "examples").mkdir()
                (provider / "examples/new.rs").touch()
                (provider / "src/lib.rs").write_text("pub fn f() {}", encoding="utf-8")
                manifest.write_text(
                    manifest.read_text("utf-8").replace("src/**", "src/lib.rs"),
                    encoding="utf-8",
                )
                self.assertEqual(
                    release.differs_from_published("wcslib-src", "1.0.0"),
                    ["Cargo.toml.orig", "examples/new.rs", "src/lib.rs", "src/old.rs"],
                )

    def test_yanked_version_blocks_a_retry(self) -> None:
        available = b'{"vers":"1.0.0","yanked":false}'
        yanked = b'{"vers":"1.0.0","yanked":true}'
        for name, entries in [
            ("wcslib-src", [yanked, available]),
            ("wcslib", [available, yanked]),
        ]:
            with (
                self.subTest(name=name),
                patch.object(release, "manifest", return_value={"version": "1.0.0"}),
                patch.object(release, "notes", return_value=("2027-01-01", "Changes")),
                patch.object(release, "download", side_effect=entries),
                patch.object(release, "differs_from_published", return_value=[]),
                patch(
                    "subprocess.run", return_value=subprocess.CompletedProcess([], 0)
                ),
                patch.dict(os.environ, GITHUB_OUTPUT=""),
                redirect_stdout(io.StringIO()) as log,
            ):
                with self.assertRaises(SystemExit):
                    release.check("refs/tags/v1.0.0")
                self.assertIn(f"{name} 1.0.0 is yanked", log.getvalue())
                self.assertIn("to publish: nothing", log.getvalue())
