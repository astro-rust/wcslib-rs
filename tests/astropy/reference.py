"""Write local Astropy reference batches for the opt-in Rust test."""

import os
from itertools import product
from pathlib import Path

import astropy
import numpy as np
from astropy import wcs
from astropy.io.fits import Header
from astropy.wcs.wcs import WCSLIB_VERSION
from numpy.typing import NDArray


def emit_batch(
    tag: str,
    points: NDArray[np.float64],
    expected: NDArray[np.float64],
    status: NDArray[np.int32],
) -> None:
    print(tag, len(points))
    for point, want, mask in zip(points, expected, status, strict=True):
        print(*point, *want, mask)


def emit_case(path: Path, is_map: bool) -> None:
    raw = path.read_bytes().rstrip(b"\r\n")
    raw += b" " * (-len(raw) % 80)
    header = Header.fromstring(raw.decode("ascii"), sep="")
    transform = wcs.WCS(header, fix=False, relax=False, key=" ").wcs
    order = [transform.lng, transform.lat]
    if transform.naxis != 2 or set(order) != {0, 1}:
        raise ValueError(f"{path.name}: expected a two-axis celestial WCS")
    print(
        path.name,
        int(is_map),
        *(transform.ctype[i] for i in order),
        transform.radesys or "-",
    )
    print(raw.hex())

    nx, ny = header.get("NAXIS1", 192), header.get("NAXIS2", 192)
    pixels = [(97, 97), tuple(transform.crpix)]
    pixels.extend(product(np.linspace(2, nx - 1, 5), np.linspace(2, ny - 1, 5)))
    if path.name == "zpn-hole.hdr":
        pixels.extend([(111, 111), (1, 1)])
    pixels = np.asarray(pixels)
    lon, lat = transform.crval[order]
    sky = [
        (lon + a, np.clip(lat + b, -89.9, 89.9))
        for a, b in product((-2, -0.5, 0, 0.5, 2), repeat=2)
    ]
    if is_map:
        sky.insert(0, (285, -66.25))
    for origin in (0, 1):
        inputs = pixels + origin - 1
        forward = transform.p2s(inputs, origin)
        world, mask = forward["world"][:, order], forward["stat"]
        emit_batch(f"p{origin}", inputs, world, mask)

        inputs = np.concatenate(
            (sky, world[(mask == 0) & np.isfinite(world).all(axis=1)])
        )
        inverse = transform.s2p(inputs[:, np.argsort(order)], origin)
        emit_batch(f"w{origin}", inputs, inverse["pixcrd"], inverse["stat"])


def main() -> None:
    checkout = os.environ.get("ASTROPY_FIXTURES_CHECKOUT")
    data = (
        Path(checkout) / "astropy" / "wcs" / "tests" / "data"
        if checkout
        else Path(wcs.__file__).parent / "tests" / "data"
    )
    maps = sorted((data / "maps").glob("*.hdr"))
    if len(maps) != 28:
        raise ValueError(
            f"{data}: expected 28 Astropy TestMaps headers, found {len(maps)}"
        )
    print(f"Astropy {astropy.__version__} / WCSLIB {WCSLIB_VERSION}")
    for path in maps:
        emit_case(path, is_map=True)
    for name in ("zpn-hole.hdr", "2wcses.hdr", "locale.hdr"):
        emit_case(data / name, is_map=False)


if __name__ == "__main__":
    main()
