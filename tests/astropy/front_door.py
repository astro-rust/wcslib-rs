"""Print sky positions of distorted images for the opt-in Rust test.

Astropy evaluates SIP with its own code and TPV with WCSLIB. Each case is a
line with the name, a line with the header in hexadecimal and one line with
pixel, longitude and latitude per grid point.
"""

import os
import warnings
from itertools import product
from pathlib import Path

import astropy
import numpy as np
from astropy import wcs
from astropy.io.fits import Header
from astropy.wcs.wcs import WCSLIB_VERSION


def main() -> None:
    warnings.simplefilter("ignore", wcs.FITSFixedWarning)
    checkout = os.environ.get("ASTROPY_FIXTURES_CHECKOUT")
    data = (
        Path(checkout) / "astropy" / "wcs" / "tests" / "data"
        if checkout
        else Path(wcs.__file__).parent / "tests" / "data"
    )
    print(f"Astropy {astropy.__version__} / WCSLIB {WCSLIB_VERSION}")
    for name in ("siponly.hdr", "irac_sip.hdr", "tpvonly.hdr"):
        raw = (data / name).read_bytes().rstrip(b"\r\n")
        raw += b" " * (-len(raw) % 80)
        # The crate reads headers strictly and refuses the older keyword.
        raw = raw.replace(b"RADECSYS=", b"RADESYS =")
        header = Header.fromstring(raw.decode("ascii"), sep="")
        nx, ny = header["NAXIS1"], header["NAXIS2"]
        pixels = np.array(
            list(product(np.linspace(1, nx, 7), np.linspace(1, ny, 7))),
        )
        sky = wcs.WCS(header).all_pix2world(pixels, 1)
        print(name)
        print(raw.hex())
        for pixel, world in zip(pixels.tolist(), sky.tolist(), strict=True):
            print(*pixel, *world)
        print()


if __name__ == "__main__":
    main()
