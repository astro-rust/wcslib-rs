"""Write pixel and world coordinates of Astropy's test headers.

Uses `astropy.wcs.WCS(header)` with its defaults: relaxed parsing and all
fixers. Each case is a line with the name and the number of axes, which is 0
if Astropy fails, a line with the header in hexadecimal and one line with pixel
and world coordinates per point.
"""

import os
import warnings
from pathlib import Path

import numpy as np
from astropy import wcs
from astropy.io.fits import Header


def main() -> None:
    checkout = os.environ.get("ASTROPY_FIXTURES_CHECKOUT")
    data = (
        Path(checkout) / "astropy" / "wcs" / "tests" / "data"
        if checkout
        else Path(wcs.__file__).parent / "tests" / "data"
    )
    warnings.simplefilter("ignore")
    for path in sorted(data.glob("**/*.hdr")):
        raw = path.read_bytes().replace(b"\r", b"")
        if b"\n" in raw.rstrip(b"\n"):
            raw = b"".join(line.ljust(80) for line in raw.splitlines())
        raw = raw.rstrip(b"\n ")
        raw += b" " * (-len(raw) % 80)
        if not all(0x20 <= byte < 0x7F for byte in raw):
            continue
        try:
            transform = wcs.WCS(Header.fromstring(raw.decode("ascii"), sep=""))
            steps = np.array([0.0, 1.0, 40.0, -7.5])
            offsets = np.stack([np.roll(steps, i) for i in range(transform.naxis)])
            pixels = transform.wcs.crpix + offsets.T
            world = transform.all_pix2world(pixels, 1)
        except wcs.WcsError:
            print(path.name, 0)
            print(raw.hex())
        else:
            print(path.name, transform.naxis)
            print(raw.hex())
            for row in np.hstack([pixels, world]).tolist():
                print(*row)
        print()


if __name__ == "__main__":
    main()
