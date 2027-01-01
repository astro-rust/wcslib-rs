"""Check the README against the built documentation and the WCSLIB submodule.

Build the documentation first, with `cargo doc`.
"""

import json
import re
import subprocess
from pathlib import Path
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parent.parent
DOCS = "https://docs.rs/wcslib/latest/"
LINK = r"^(?://! )?\[([^\]]+)\]: (\S+)$"


def output(*command: str) -> str:
    return subprocess.check_output(command, cwd=ROOT, text=True)


def main() -> None:
    readme = (ROOT / "README.md").read_text(encoding="utf-8")
    links = dict(re.findall(LINK, readme, re.MULTILINE))
    metadata = output(
        "cargo", "metadata", "--locked", "--no-deps", "--format-version=1"
    )
    docs = Path(json.loads(metadata)["target_directory"]) / "doc"
    problems = []
    for target in links.values():
        url = urlsplit(target.removeprefix(DOCS))
        page = docs / url.path
        if not target.startswith(DOCS) or not page.is_file():
            problems.append(f"no page for {target}")
        elif url.fragment and f'id="{url.fragment}"' not in page.read_text("utf-8"):
            problems.append(f"no anchor for {target}")

    root = (ROOT / "src/lib.rs").read_text(encoding="utf-8")
    local = dict(re.findall(LINK, root, re.MULTILINE))
    if different := links.keys() ^ local.keys():
        problems.append(f"only in README.md or src/lib.rs: {sorted(different)}")

    commit = output("git", "ls-tree", "HEAD", "wcslib-src/wcslib").split()[2]
    for name in (
        "README.md",
        "wcslib-src/README.md",
        "docs/wcslib-fixes.md",
        "docs/testing.md",
    ):
        text = (ROOT / name).read_text(encoding="utf-8")
        if set(re.findall(r"\b[0-9a-f]{40}\b", text)) != {commit}:
            problems.append(f"{name} does not name the WCSLIB commit {commit}")

    if problems:
        raise SystemExit("\n".join(problems))
    print(f"{len(links)} links and the WCSLIB commit are right")


if __name__ == "__main__":
    main()
