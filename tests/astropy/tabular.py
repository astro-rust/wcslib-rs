"""Print Astropy's results for WCS headers with -TAB axes.

One block per case:
  case NAME NAXIS
  header HEX
  array EXTNAME EXTVER COLUMN SHAPE (in TDIM order, comma-separated), then a line of values
  rows N, then N lines of pixel (origin 1), N of world, N of pixel coordinates
"""

import astropy
import numpy as np
from astropy import wcs
from astropy.io import fits
from astropy.utils.data import get_pkg_data_filename
from astropy.wcs.tests.helper import SimModelTAB
from astropy.wcs.wcs import WCSLIB_VERSION

PATH = get_pkg_data_filename("data/tab-time-last-axis.fits", "astropy.wcs.tests")


def write(name: str, hdus: fits.HDUList, pixel: np.ndarray) -> None:
    header = hdus[0].header
    reference = wcs.WCS(header, hdus)
    world = reference.wcs_pix2world(pixel, 1)
    back = reference.wcs_world2pix(world, 1)
    print("case", name, reference.naxis)
    print("header", header.tostring(padding=False).encode("ascii").hex())
    for hdu in hdus[1:]:
        for column in hdu.columns.names:
            cell = np.asarray(hdu.data[column][0], dtype=np.float64)
            shape = ",".join(str(length) for length in reversed(cell.shape))
            print("array", hdu.name, hdu.ver, column, shape)
            print(*cell.ravel().tolist())
    print("rows", len(pixel))
    for values in (pixel, world, back):
        for row in values.tolist():
            print(*row)


def main() -> None:
    print("Astropy", astropy.__version__, "with WCSLIB", WCSLIB_VERSION)
    rng = np.random.default_rng(1)
    with fits.open(PATH) as hdus:
        write("time-last-axis", hdus, 1 + rng.random((200, 3)) * [2047, 2047, 127])
    model = SimModelTAB(nx=150, ny=200)
    # Some points lie outside the table.
    write("two-dimensional", model.hdulist, rng.random((200, 2)) * [156, 206] - 2)
    model = SimModelTAB(crpix=[10, 20], crval=[3, 5], cdelt=[0.5, -2])
    write("scaled-index", model.hdulist, 1 + rng.random((200, 2)) * [149, 199])


main()
