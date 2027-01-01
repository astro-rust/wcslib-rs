"""Write Astropy's pixel scales, footprints and slices for tests/astropy_image.rs.

Each case starts with a line `header` and the header in hexadecimal. The lines
after it have the name of a quantity and its numbers. Pixels count from 0.
"""

import warnings

import astropy
import numpy as np
from astropy import wcs
from astropy.io.fits import Header
from astropy.wcs import utils
from astropy.wcs.wcs import WCSLIB_VERSION

SKY = """\
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
CRPIX1  = 50.0
CRPIX2  = 60.0
CRVAL1  = 83.0
CRVAL2  = 22.0
CUNIT1  = 'deg'
CUNIT2  = 'deg'
"""
CASES = {
    "square": SKY + "CDELT1  = -0.01\nCDELT2  = 0.01\n",
    "rotated": SKY
    + "CD1_1   = -0.03\nCD1_2   = 0.004\nCD2_1   = 0.005\nCD2_2   = 0.01\n",
    "matrix": SKY + "CDELT1  = -0.02\nCDELT2  = 0.01\nPC1_2   = 0.3\nPC2_1   = -0.2\n",
    "wrap": SKY.replace("83.0", "0.0") + "CDELT1  = -0.01\nCDELT2  = 0.02\n",
    "sip": SKY.replace("TAN", "TAN-SIP")
    + "CD1_1   = -0.01\nCD2_2   = 0.01\nA_ORDER = 2\nA_2_0   = 1.0E-5\nA_1_1   = 3.0E-6\n"
    + "B_ORDER = 2\nB_0_2   = -2.0E-5\n",
    "cube": SKY
    + "CTYPE3  = 'FREQ'\nCUNIT3  = 'Hz'\nCRVAL3  = 1.4E9\nCDELT1  = -0.01\nCDELT2  = 0.01\n"
    + "CDELT3  = 1.0E6\nPC1_2   = 0.2\n",
}
SHAPE = (100, 120)
PIXEL = (20.0, 70.0, 5.0)


def emit(name: str, numbers: object) -> None:
    print(name, *(repr(float(x)) for x in np.ravel(np.asarray(numbers, dtype=float))))


def derivatives(w: wcs.WCS, pixel: np.ndarray) -> np.ndarray:
    """Differences over one pixel around the pixel, the short way in longitude."""
    columns = []
    for axis in range(w.naxis):
        start = pixel.copy()
        start[axis] -= 0.5
        columns.append(utils.local_partial_pixel_derivatives(w, *start)[:, axis])
    matrix = np.stack(columns, axis=1)
    matrix[0] = (matrix[0] + 180.0) % 360.0 - 180.0
    return matrix


def emit_case(name: str, text: str) -> None:
    print("header", name, text.encode("ascii").hex())
    w = wcs.WCS(Header.fromstring(text, sep="\n"))
    emit("matrix", w.pixel_scale_matrix)
    emit("scales", utils.proj_plane_pixel_scales(w))
    emit("correlation", w.axis_correlation_matrix)
    pixel = np.array(PIXEL[: w.naxis])
    emit("derivatives", derivatives(w, pixel))
    starts, steps = [10, 30, 2], [1, 1, 1] if name == "sip" else [3, 2, 4]
    view = tuple(slice(a, None, b) for a, b in zip(starts, steps, strict=True))
    sliced = w.slice(view[: w.naxis], numpy_order=False)
    emit("slice", [*starts[: w.naxis], *steps[: w.naxis]])
    emit("sliced", sliced.pixel_to_world_values(*pixel))
    if w.naxis == 2:
        emit("area", utils.proj_plane_pixel_area(w))
        emit("distorted", utils.is_proj_plane_distorted(w))
        emit("centers", w.calc_footprint(axes=SHAPE, center=True))
        emit("edges", w.calc_footprint(axes=SHAPE, center=False))
        other = wcs.WCS(Header.fromstring(CASES["rotated"], sep="\n"))
        if name != "wrap":
            emit("there", utils.pixel_to_pixel(w, other, *pixel))


def main() -> None:
    warnings.simplefilter("ignore")
    print(f"Astropy {astropy.__version__} / WCSLIB {WCSLIB_VERSION}")
    for name, text in CASES.items():
        emit_case(name, text)


if __name__ == "__main__":
    main()
