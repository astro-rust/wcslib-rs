"""Compare the Rust declarations of C functions with their C prototypes."""

import os
import re
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NUMBERS = {"double": "double", "f64": "double", "c_double": "double"}
NUMBERS |= {"int": "int", "i32": "int", "c_int": "int"}
NUMBERS |= {"size_t": "size", "usize": "size", "char": "char", "c_char": "char"}
type Type = tuple[int, str]


def run(*command: str, **variables: str) -> str:
    environment = os.environ | variables
    return subprocess.check_output(command, cwd=ROOT, env=environment, text=True)


def normal(text: str) -> Type:
    """Pointer depth and number type, or `other` for structs and void."""
    if re.search(r"\bfn\b|\(\s*\*\s*\w*\s*\)\s*\(", text):
        return 1, "other"
    numbers = [NUMBERS[word] for word in re.findall(r"\w+", text) if word in NUMBERS]
    structure = not numbers or re.search(r"\bstruct\b", text)
    return text.count("*") + text.count("["), "other" if structure else numbers[0]


def signature(result: str, arguments: str) -> list[Type]:
    parts = re.split(r",(?![^(]*\))", arguments)
    types = [re.sub(r"^\s*\w+:(?!:)", "", part) for part in parts]
    return [normal(result), *(normal(part) for part in types if part.strip() != "void")]


def agree(rust: Type, c: Type) -> bool:
    # Rust uses opaque pointers for WCSLIB structs. For those, check only
    # that both sides are pointers.
    untyped = "other" in (rust[1], c[1]) and min(rust[0], c[0]) > 0
    return untyped or rust == c


def main() -> None:
    # Expanding the accessor macros needs an unstable option of rustc.
    options = ("--locked", "--lib", "--", "-Zunpretty=expanded")
    source = run("cargo", "rustc", *options, RUSTC_BOOTSTRAP="1")
    for owner, raw in re.findall(
        r"impl Value for ([^{]+?) \{\s*type Raw = ([^;]+);", source
    ):
        source = source.replace(f"<{owner} as Value>::Raw", raw)
    rust = {}
    for block in re.findall(r'extern "C" \{([^{}]*)\}', source):
        for name, arguments, result in re.findall(
            r"\bfn (\w+)\s*\(([^;]*)\)([^;)]*);", block
        ):
            rust[name] = signature(result, arguments.strip().rstrip(",") or "void")

    includes = ("-Iwcslib-src", "-Iwcslib-src/wcslib/C")
    shims = sorted(str(path) for path in (ROOT / "src/shim").glob("*.c"))
    c = "".join(run("cc", "-E", "-P", *includes, shim) for shim in shims)
    problems = []
    for name, declared in sorted(rust.items()):
        prototype = (
            rf"(\w[\w\s*]*[\s*]){name}\s*\(((?:[^(){{}};]|\([^()]*\))*)\)\s*[;{{]"
        )
        found = [
            match for match in re.findall(prototype, c) if "return" not in match[0]
        ]
        if not found:
            problems.append(f"{name}: no C prototype")
        for result, arguments in found:
            actual = signature(result, arguments)
            if len(declared) != len(actual) or not all(map(agree, declared, actual)):
                problems.append(f"{name}: Rust {declared}, C {actual}")
                break
    if problems or not rust:
        raise SystemExit("\n".join(problems) or "no declarations found")
    print(f"{len(rust)} declarations agree with the C prototypes")


if __name__ == "__main__":
    main()
