"""Measure what the tests run: the Rust code, the C shim and WCSLIB.

Usage: CC=clang uv run python scripts/coverage.py [cargo llvm-cov options]

Needs cargo-llvm-cov, the rustup component llvm-tools, and a Clang with the LLVM
version of rustc, because the Rust and the C code write into one profile. With `--html`, for example, the
options give the report by line in place of the table. The examples of the
documentation are not part of the measurement, which stable Rust cannot do.
"""

import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GROUPS = {
    "Rust code": "src",
    "C shim": "src/shim",
    "WCSLIB": "wcslib-src/wcslib/C",
}


def llvm_version(*command: str) -> str:
    text = subprocess.check_output(command, text=True)
    version = re.search(r"(?:LLVM|clang) version:? (\d+)", text)
    if version is None or "Apple" in text:
        raise SystemExit(f"{command[0]} is not a Clang of the LLVM project.")
    return version[1]


def group(path: Path) -> str | None:
    """The group with the longest directory that holds the file."""
    directories = [name for name in GROUPS if path.is_relative_to(ROOT / GROUPS[name])]
    return max(directories, key=lambda name: len(GROUPS[name]), default=None)


def row(name: str, counts: list[dict[str, dict[str, int]]]) -> str:
    cells = []
    for kind in ("lines", "functions"):
        total = sum(count[kind]["count"] for count in counts)
        covered = sum(count[kind]["covered"] for count in counts)
        cells.append(f"{covered} of {total} | {100 * covered / total:.0f}%")
    return f"| {name} | {' | '.join(cells)} |"


def main() -> None:
    compiler = os.environ.get("CC", "clang")
    rust, clang = llvm_version("rustc", "-vV"), llvm_version(compiler, "--version")
    if rust != clang:
        raise SystemExit(f"rustc has LLVM {rust}, {compiler} has {clang}. Set CC.")
    command = ["cargo", "llvm-cov", "--locked", "--workspace", "--include-ffi"]
    environment = os.environ | {"CC": compiler}
    if options := sys.argv[1:]:
        subprocess.run([*command, *options], cwd=ROOT, env=environment, check=True)
        return
    command += ["--json", "--summary-only"]
    report = subprocess.run(
        command, cwd=ROOT, env=environment, check=True, stdout=subprocess.PIPE
    )
    files: dict[str, dict[str, dict]] = {name: {} for name in GROUPS}
    for file in json.loads(report.stdout)["data"][0]["files"]:
        path = Path(file["filename"])
        # Headers with macros have no functions of their own.
        if (name := group(path)) and file["summary"]["functions"]["count"]:
            relative = path.relative_to(ROOT / GROUPS[name]).as_posix()
            files[name][relative] = file["summary"]
    for name, summaries in files.items():
        print(
            f"\n| {name} | Lines | | Functions | |\n| --- | ---: | ---: | ---: | ---: |"
        )
        for file, summary in sorted(summaries.items()):
            print(row(f"`{file}`", [summary]))
        print(row("**All**", list(summaries.values())))


if __name__ == "__main__":
    main()
