"""Write Astropy reference results for tests/astropy_operations.rs.

Each result is a line with the operation and its arguments, then a line with
text results and a line with numbers.
"""

from pathlib import Path

import astropy
import numpy as np
from astropy import wcs
from astropy.io.fits import Header
from astropy.wcs import _wcs
from astropy.wcs.wcs import WCSLIB_VERSION

CUBE = """\
CTYPE1  = 'RA---SIN'
CTYPE2  = 'FREQ'
CTYPE3  = 'DEC--SIN'
CTYPE4  = 'STOKES'
CUNIT1  = 'deg'
CUNIT2  = 'GHz'
CUNIT3  = 'deg'
CRPIX1  = 64.5
CRPIX2  = 3.0
CRPIX3  = 64.5
CRPIX4  = 1.0
CRVAL1  = 83.0
CRVAL2  = 1.42
CRVAL3  = 22.0
CRVAL4  = 1.0
CDELT1  = -0.25
CDELT2  = 0.001
CDELT3  = 0.25
CDELT4  = 1.0
PC1_3   = 0.2
RESTFRQ = 1.42040575E9
"""
CHAINS = (("VOPT-F2W", "WAVE-F2W", "FREQ"), ("ZOPT-???", "VRAD", "ENER", "VELO-F2V"))


def emit(operation: str, texts: list[str], numbers: object) -> None:
    print(operation)
    print(*(text.strip() or "-" for text in texts))
    print(*(repr(float(x)) for x in np.ravel(np.asarray(numbers, dtype=float))))


def read(text: str) -> _wcs.Wcsprm:
    header = Header.fromstring(text, sep="\n")
    return wcs.WCS(header, fix=False, relax=False).wcs


def emit_header(text: str) -> _wcs.Wcsprm:
    print("header", text.encode("ascii").hex())
    return read(text)


def emit_sub(w: _wcs.Wcsprm, name: str, axes: list[int]) -> None:
    sub = w.sub(axes)
    sub.set()
    pixels = np.arange(1, 1 + 5 * sub.naxis).reshape(5, sub.naxis) * 2.0
    world = sub.p2s(pixels, 1)["world"]
    emit(f"sub {name}", list(sub.ctype), np.concatenate([pixels, world]))


def main() -> None:
    print(f"Astropy {astropy.__version__} / WCSLIB {WCSLIB_VERSION}")
    data = Path(wcs.__file__).parent / "tests" / "data"
    raw = (data / "3d_cd.hdr").read_bytes().decode("ascii").replace("\n", "")
    lines = [raw[i : i + 80] for i in range(0, len(raw), 80)]
    w = emit_header("\n".join(lines))
    emit_sub(w, "celestial", [wcs.WCSSUB_CELESTIAL])
    emit_sub(w, "2,1,0", [3, 2, 1])

    w = emit_header(CUBE)
    emit_sub(w, "celestial", [wcs.WCSSUB_CELESTIAL])
    emit_sub(w, "latitude,longitude", [wcs.WCSSUB_LATITUDE, wcs.WCSSUB_LONGITUDE])
    emit_sub(w, "stokes,new,spectral", [wcs.WCSSUB_STOKES, 0, wcs.WCSSUB_SPECTRAL])
    emit_sub(w, "except-spectral", [-wcs.WCSSUB_SPECTRAL])
    emit_sub(w, "3,celestial,time,1", [4, wcs.WCSSUB_CELESTIAL, wcs.WCSSUB_TIME, 2])

    others = {
        "date": CUBE + "DATE-OBS= '2014-01-01T00:00:00'\n",
        "tile": CUBE.replace("CRPIX1  = 64.5", "CRPIX1  = -35.5"),
        "shift": CUBE.replace("CRPIX1  = 64.5", "CRPIX1  = 64.25"),
        "crval": CUBE.replace("CRVAL1  = 83.0", "CRVAL1  = 83.00001"),
    }
    for other in others.values():
        b = read(other)
        b.set()
        equal = [
            w.compare(b, ancillary | crpix, tolerance)
            for ancillary in (0, wcs.WCSCOMPARE_ANCILLARY)
            for crpix in (0, wcs.WCSCOMPARE_TILING, wcs.WCSCOMPARE_CRPIX)
            for tolerance in (0.0, 1.5e-5, 3e-5, 1.0)
        ]
        emit(f"compare {other.encode('ascii').hex()}", [], equal)

    # Longitude (1) or latitude (2) given. Astropy passes its mixpix argument
    # unchanged to WCSLIB, which counts from 0, and accepts only 1 to naxis.
    for axis, pixel, known, span in (
        (2, 50.0, 1, (10.0, 40.0)),
        (2, 500.0, 1, (10.0, 40.0)),
        (2, 60.0, 2, (70.0, 84.0)),
        (2, 60.0, 2, (84.0, 95.0)),
    ):
        world = np.array([84.0, 1.42e9, 21.0, 1.0])
        pixels = np.zeros(4)
        pixels[axis] = pixel
        try:
            w.mix(axis, known, span, 1.0, 5, world, pixels, 0)
            numbers = [*world, *pixels]
        except wcs.NoSolutionError:
            numbers = []
        emit(f"mix {axis} {pixel} {known} {span[0]} {span[1]}", [], numbers)

    pixels = np.array([[1.0, c, 3.0, 1.0] for c in range(1, 200, 20)])
    for chain in CHAINS:
        for ctype in chain:
            w.sptr(ctype)
            emit(
                f"sptr {ctype}",
                [w.ctype[1], str(w.cunit[1]).replace(" ", "")],
                w.p2s(pixels, 1)["world"],
            )

    w = emit_header("CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCRVAL2  = 90.0\n")
    sky = [[10.0, 80.0], [10.0, 0.0], [10.0, -50.0]]
    for checks in (True, False):
        w.bounds_check(checks, checks)
        out = w.s2p(sky, 1)
        pixels = np.where(out["stat"][:, None] == 0, out["pixcrd"], np.nan)
        emit(f"bounds {int(checks)}", [], pixels)


if __name__ == "__main__":
    main()
