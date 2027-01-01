"""Compare the crate with the reference evaluation of the papers.

    uv run --locked python validation/compare.py

For each header in `validation/headers`, `reference.py` computes points of which
it knows the pixel, the plane of projection and the sky. The crate converts the
pixels to the sky and the sky to pixels. The exit status is 1 if a difference is
above the tolerance or the crate rejects a point.
"""

import math
import subprocess
import sys
from pathlib import Path

from reference import Header, Reference

# Written down before the first comparison, the same for every case. It is the
# separation on the sky in degrees (3.6 micro-arcseconds). On an axis that is not
# celestial it is relative to the largest value of the axis.
TOLERANCE = 1e-9

ROOT = Path(__file__).resolve().parents[1]
HEADERS = Path(__file__).resolve().parent / "headers"

LONGITUDES = range(-172, 173, 43)
LATITUDES = range(-83, 86, 24)
# The lowest native latitude sampled, where a projection does not show the whole
# sphere or its scale grows without limit. The others start at -83. Poles, edges
# and the exact limits of a projection are not sampled.
LOWEST = {
    "AZP": 20,
    "SZP": 30,
    "TAN": 10,
    "SIN": 30,
    "ZPN": -30,
    "AIR": 10,
}
# The distorted images have a field of one degree around the reference point.
FIELD = (0.1, 0.3, 0.5, 0.7, 0.9)
# Intermediate coordinates of axes that are not celestial, in units of CDELTi.
STEPS = (-40.0, -7.5, 0.0, 12.25, 60.0)


def natives(reference: Reference) -> list[tuple[float, float]]:
    if not reference.sky:
        return [(0.0, 0.0)] * len(STEPS)
    if reference.distorted:
        latitudes = [90 - radius for radius in FIELD]
    elif reference.code == "COP":  # shows less than 90 degrees around theta_a
        latitudes = [t for t in LATITUDES if abs(t - reference.pv[1]) < 65]
    else:
        lowest = LOWEST.get(reference.code, -90)
        latitudes = [theta for theta in LATITUDES if theta >= lowest]
    return [(float(phi), float(theta)) for theta in latitudes for phi in LONGITUDES]


def run_crate(lines: list[str]) -> list[list[float] | None]:
    """The results of `examples/transform_lines.rs`, None for a rejected point."""
    command = ["cargo", "run", "--quiet", "--locked", "--example", "transform_lines"]
    result = subprocess.run(
        command,
        input="\n".join(lines),
        stdout=subprocess.PIPE,
        text=True,
        cwd=ROOT,
        check=True,
    )
    return [
        None if line.startswith("invalid") else [float(word) for word in line.split()]
        for line in result.stdout.splitlines()
    ]


def separation(a, b) -> float:
    """Angle between two positions [longitude, latitude], all in degrees."""
    (lng_a, lat_a), (lng_b, lat_b) = [[math.radians(v) for v in p] for p in (a, b)]
    h = math.sin((lat_a - lat_b) / 2) ** 2
    h += math.cos(lat_a) * math.cos(lat_b) * math.sin((lng_a - lng_b) / 2) ** 2
    return math.degrees(2 * math.asin(min(1, math.sqrt(h))))


def largest(reference: Reference, expected, actual, distance) -> float:
    """The largest difference, on the sky and on every other axis."""
    worst = 0.0
    for a, b in zip(expected, actual, strict=True):
        if b is None or not all(math.isfinite(value) for value in b):
            return math.inf
        if reference.sky:
            lng, lat = reference.sky
            worst = max(worst, distance((a[lng], a[lat]), (b[lng], b[lat])))
        for i in range(reference.naxis):
            if not reference.sky or i not in reference.sky:
                scale = max(abs(row[i]) for row in expected)
                worst = max(worst, abs(a[i] - b[i]) / scale)
    return worst


def main() -> int:
    cases, lines = [], []
    for path in sorted(HEADERS.glob("*.hdr")):
        header = Header(path)
        reference = Reference(header)
        others = [reference.cdelt * step for step in STEPS]
        points = reference.points(natives(reference), others)
        cases.append((path.stem, header.title, reference, *points))
        name = path.relative_to(ROOT).as_posix()
        pixels, _, worlds = points
        for direction, rows in (("pixel_to_world", pixels), ("world_to_pixel", worlds)):
            for row in rows:
                lines.append(f"{direction} {name} " + " ".join(map(repr, row.tolist())))
    if not cases:
        raise SystemExit(f"No .hdr files found in {HEADERS}")
    results = iter(run_crate(lines))

    print("| Case | Defined in | Points | To world | To pixels | Result |")
    print("| --- | --- | ---: | ---: | ---: | --- |")
    failures = 0
    for name, title, reference, pixels, planes, worlds in cases:
        sky = largest(reference, worlds, [next(results) for _ in worlds], separation)
        # A pixel difference counts by what it is in the plane of projection.
        back = [next(results) for _ in pixels]
        plane = [pixel and reference.intermediate(pixel) for pixel in back]
        pixel = largest(reference, planes, plane, math.dist)
        passed = max(sky, pixel) <= TOLERANCE
        failures += not passed
        print(
            f"| {name} | {title} | {len(pixels)} | {sky:.1e} | {pixel:.1e} "
            f"| {'pass' if passed else 'FAIL'} |"
        )
    if next(results, "end") != "end":
        raise SystemExit("the crate printed more results than there are points")
    print(f"\n{len(cases)} cases, {failures} above {TOLERANCE:.0e}")
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
