"""Compare the speed of the wrapper with direct calls of WCSLIB.

Usage: python3 scripts/benchmark.py [rounds]

Builds examples/throughput.rs and benchmarks/direct.c against the same compiled
WCSLIB and runs them in turn. The table has the shortest time of all rounds,
which other programs on the machine disturb least. Needs Linux or macOS.
"""

import json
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


def run(program: Path, results: dict[str, list[float]]) -> Times:
    """Run a program and compare its results with those of earlier runs."""
    times = {}
    for line in subprocess.check_output([program], cwd=ROOT, text=True).splitlines():
        image, operation, rows, form, time, *values = line.split(" ")
        case = f"{image} {operation} {rows}"
        times[case, form] = float(time)
        numbers = [float(value) for value in values]
        for a, b in zip(results.setdefault(case, numbers), numbers, strict=True):
            if abs(a - b) > TOLERANCE:
                raise SystemExit(f"{case}: {a} and {b}")
    return times


def main() -> None:
    rounds = int(sys.argv[1]) if len(sys.argv) > 1 else 10
    best: Times = {}
    with tempfile.TemporaryDirectory(prefix="wcslib-benchmark-") as scratch:
        programs = build(Path(scratch))
        results: dict[str, list[float]] = {}
        for _ in range(rounds):
            for program in programs:
                for key, time in run(program, results).items():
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
