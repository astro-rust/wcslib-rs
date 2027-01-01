"""Write reference coordinates from Astropy's own SIP code for the Rust test.

Astropy evaluates SIP in ``astropy/wcs/src/sip.c``. It removes the keywords from
the header that WCSLIB gets, so ``all_pix2world`` and ``all_world2pix`` are
independent of WCSLIB's distortion functions.
"""

import os
import warnings
from pathlib import Path

import astropy
import numpy as np
from astropy import wcs
from astropy.io import fits

CASES = {
    "irac_sip.hdr": None,
    "siponly.hdr": None,
    "sip.fits": 0,
    "sip2.fits": 0,
    "j94f05bgq_flt.fits": 1,
}
KEYWORDS = (
    "CTYPE",
    "CRPIX",
    "CRVAL",
    "CDELT",
    "CUNIT",
    "CD",
    "PC",
    "A_",
    "B_",
    "AP_",
    "BP_",
)
SCALARS = ("LONPOLE", "LATPOLE", "RADESYS", "EQUINOX", "WCSAXES")


def read_header(path: Path, extension: int | None) -> fits.Header:
    if extension is None:
        text = path.read_bytes().rstrip(b"\r\n").decode("ascii")
        return fits.Header.fromstring(text, sep="\n" if "\n" in text else "")
    with fits.open(path) as hdus:
        return hdus[extension].header


def main() -> None:
    default = Path(astropy.__file__).parent / "wcs/tests/data"
    data = Path(os.environ.get("ASTROPY_WCS_TEST_DATA", default))
    print("Astropy", astropy.__version__)
    for name, extension in CASES.items():
        header = read_header(data / name, extension)
        # The WCS keywords alone: other HDUs hold the lookup tables of
        # j94f05bgq_flt.fits, which are not part of this comparison.
        cards = [
            card
            for card in header.cards
            if card.keyword.startswith(KEYWORDS) or card.keyword in SCALARS
        ]
        header_2d = fits.Header([("NAXIS", 2), *cards])
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            transform = wcs.WCS(header_2d, fix=False)
        if transform.sip is None:
            raise ValueError(f"{name}: no SIP")
        if name == "j94f05bgq_flt.fits":
            # The test image is 1 by 1. Sample the range given by ONAXIS1
            # and ONAXIS2 (4096 by 2048), including the original pixel (1, 1).
            size = [header["ONAXIS1"], header["ONAXIS2"]]
        else:
            size = [header.get("NAXIS1", 256), header.get("NAXIS2", 256)]
        axes = [np.linspace(1, n, 9) for n in size]
        pixels = np.stack(np.meshgrid(*axes), axis=-1).reshape(-1, 2)
        if len(np.unique(pixels, axis=0)) != len(pixels):
            raise ValueError(f"{name}: repeated pixel on the SIP grid")
        world = transform.all_pix2world(pixels, 1)
        back = transform.all_world2pix(world, 1, tolerance=1e-10, maxiter=100)
        text = header_2d.tostring(sep="", endcard=True, padding=False)
        print(name, len(pixels), text.encode("ascii").hex())
        for values in zip(pixels, world, back, strict=True):
            print(*np.concatenate(values).tolist())


if __name__ == "__main__":
    main()
