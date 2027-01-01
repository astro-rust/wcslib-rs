"""Compare the speed of the wrapper with direct calls of WCSLIB.

Usage: uv run python scripts/benchmark.py [rounds | --check]

Builds examples/throughput.rs and benchmarks/direct.c against the same compiled
WCSLIB and runs them in turn. The table has the shortest time of all rounds,
which other programs on the machine disturb least. Needs Linux or macOS.
"""

import json
import math
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Between the results of both programs, in the unit of each axis.
TOLERANCE = 1e-6

type Times = dict[tuple[str, str], float]


def build(scratch: Path) -> tuple[Path, Path]:
    """Build the Rust and the C program."""
    command = ["cargo", "build", "--locked", "--release", "--example", "throughput"]
    output = subprocess.check_output(
        [*command, "--message-format=json"], cwd=ROOT, text=True
    )
    wrapper = library = None
    for line in output.splitlines():
        message = json.loads(line)
        if executable := message.get("executable"):
            wrapper = Path(executable)
        elif "wcslib-src" in message.get("package_id", "") and "out_dir" in message:
            library = Path(message["out_dir"])
    if wrapper is None or library is None:
        raise SystemExit("Cargo did not name the program and the library.")
    direct = scratch / "direct"
    subprocess.run(
        [os.environ.get("CC", "cc"), "-std=c11", "-O3", "-Iwcslib-src/wcslib/C"]
        + ["benchmarks/direct.c", library / "libwcs.a", "-lm", "-o", direct],
        cwd=ROOT,
        check=True,
    )
    return wrapper, direct


def coordinates(program: Path) -> str:
    """Run each transform once, without timing."""
    return subprocess.check_output([program, "--check"], cwd=ROOT, text=True)


def compare(wrapper: str, direct: str) -> None:
    """Check all coordinates, including the number of cases and values."""
    cases = {
        f"{image} {direction} {rows}": rows * axes
        for image, axes in (("tan", 2), ("cube", 3))
        for rows in (1, 10, 1000, 100_000)
        for direction in ("forward", "inverse")
    }
    rust, c = wrapper.splitlines(), direct.splitlines()
    if len(rust) != len(c) or len(rust) != len(cases):
        raise SystemExit(f"expected {len(cases)} cases from each program")
    for (case, count), left, right in zip(cases.items(), rust, c, strict=True):
        prefix = case + " "
        if not (left.startswith(prefix) and right.startswith(prefix)):
            raise SystemExit(f"expected {case}")
        a, b = left[len(prefix) :].split(), right[len(prefix) :].split()
        if len(a) != count or len(b) != count:
            raise SystemExit(f"expected {count} values for {case}")
        for index, (x, y) in enumerate(zip(map(float, a), map(float, b), strict=True)):
            if not (math.isfinite(x) and math.isfinite(y) and abs(x - y) <= TOLERANCE):
                raise SystemExit(f"{case} value {index}: {x} and {y}")


def run(program: Path) -> Times:
    """Collect times from one round."""
    times = {}
    for line in subprocess.check_output([program], cwd=ROOT, text=True).splitlines():
        image, operation, rows, form, time = line.split()
        case = f"{image} {operation} {rows}"
        times[case, form] = float(time)
    return times


def main() -> None:
    best: Times = {}
    with tempfile.TemporaryDirectory(prefix="wcslib-benchmark-") as scratch:
        programs = build(Path(scratch))
        compare(coordinates(programs[0]), coordinates(programs[1]))
        if sys.argv[1:] == ["--check"]:
            return
        rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 10
        for _ in range(rounds):
            for program in programs:
                for key, time in run(program).items():
                    best[key] = min(time, best.get(key, time))

    print("| Image | Work | Rows | C | One point | Slices | New result |")
    print("| --- | --- | ---: | ---: | ---: | ---: | ---: |")
    for (case, form), direct in best.items():
        if form != "c":
            continue
        cells = [*case.split(" "), f"{direct:.0f} ns"]
        for form in ("one", "into", "new"):
            time = best.get((case, form))
            cells.append("" if time is None else f"{time:.0f} ns ({time / direct:.2f})")
        print(f"| {' | '.join(cells)} |")


if __name__ == "__main__":
    main()
