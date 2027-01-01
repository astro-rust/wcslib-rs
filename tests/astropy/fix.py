"""Write the results of Astropy's Wcsprm.fix() for the opt-in Rust test.

One line per value, text in hexadecimal. See tests/astropy_fix.rs.
"""

import os
import warnings
from pathlib import Path

import astropy
from astropy.io import fits
from astropy.wcs import _wcs

FIXERS = ("cdfix", "datfix", "obsfix", "unitfix", "spcfix", "celfix", "cylfix")

SYNTHETIC = {
    "units": ["CTYPE1  = 'RA---TAN'", "CTYPE2  = 'DEC--TAN'", "CTYPE3  = 'FREQ    '"]
    + ["CUNIT1  = 'DEG     '", "CUNIT2  = 'degrees '", "CUNIT3  = 'HZ      '"],
    "gls": ["CTYPE1  = 'RA---GLS'", "CTYPE2  = 'DEC--GLS'", "CRVAL1  = 83.0"]
    + ["CRVAL2  = 22.0", "PV2_1   = 0.0"],
    "ncp": ["CTYPE1  = 'RA---NCP'", "CTYPE2  = 'DEC--NCP'", "CRVAL2  = 60.0"],
    "ncp-equator": ["CTYPE1  = 'RA---NCP'", "CTYPE2  = 'DEC--NCP'"],
    "aips-velocity": ["CTYPE1  = 'VELO-LSR'", "CRVAL1  = 1000.0", "RESTFRQ = 1.4E9"],
    "aips-frequency": ["CTYPE1  = 'FREQ-OBS'", "CRVAL1  = 1.4E9", "RESTFRQ = 1.4E9"],
    "old-date": ["CTYPE1  = 'X       '", "DATE-OBS= '31/12/99'"],
    "bad-date": ["CTYPE1  = 'X       '", "DATE-OBS= '31/12/F9'"],
    "bad-begin": ["CTYPE1  = 'X       '", "DATE-BEG= '31/12/99'"],
    "epoch": ["CTYPE1  = 'X       '", "JEPOCH  = 2001.5"],
    "mjd": ["CTYPE1  = 'X       '", "MJD-AVG = 53925.853472"]
    + ["MJDREFI = 50000", "MJDREFF = 0.25"],
    "geodetic": ["CTYPE1  = 'X       '", "OBSGEO-L= 148.26", "OBSGEO-B= -33.0"]
    + ["OBSGEO-H= 415.0"],
    "geocentric": ["CTYPE1  = 'X       '", "OBSGEO-X= -4554231.5"]
    + ["OBSGEO-Y= 2816759.1", "OBSGEO-Z= -3454036.3"],
    "incomplete": ["CTYPE1  = 'X       '", "OBSGEO-X= -4554231.5"],
    "cd": ["CTYPE1  = 'X       '", "CTYPE2  = 'Y       '", "CD1_1   = 2.0"],
}


def text(value: str) -> str:
    return value.encode("ascii").hex() or "-"


def emit_case(name: str, raw: bytes) -> None:
    header = fits.Header.fromstring(raw.decode("ascii"), sep="")
    if "A_ORDER" in header or "A_1_0" in header:
        # The treatment of SIP differs between WCSLIB versions.
        return
    size = [header.get(f"NAXIS{i + 1}", 1) for i in range(31)]
    try:
        params = _wcs.Wcsprm(header=raw, relax=False)
    except (KeyError, ValueError):
        return
    size = size[: params.naxis]
    result = params.fix(translate_units="shd", naxis=size)
    print("case", name, raw.hex())
    print("size", *size)
    for fixer in FIXERS:
        print(fixer, text(result[fixer]))
    try:
        params.set()
    except ValueError:
        print("unset")
        return
    print("ctype", *(text(value) for value in params.ctype))
    print("cunit", *(text(str(value).replace(" ", "")) for value in params.cunit))
    print("values", *params.crpix, *params.crval, *params.cdelt)


def main() -> None:
    warnings.simplefilter("ignore")
    checkout = os.environ.get("ASTROPY_FIXTURES_CHECKOUT")
    root = Path(checkout) / "astropy" if checkout else Path(astropy.__file__).parent
    data = root / "wcs" / "tests" / "data"
    print(f"Astropy {astropy.__version__} / WCSLIB {_wcs.WCSLIB_VERSION}".strip())
    for name, cards in SYNTHETIC.items():
        emit_case(name, b"".join(card.encode().ljust(80) for card in cards))
    for path in sorted(data.rglob("*.hdr")):
        raw = path.read_bytes()
        if b"\n" in raw.rstrip(b"\r\n"):
            raw = b"".join(line.rstrip(b"\r").ljust(80) for line in raw.splitlines())
        else:
            raw = raw.rstrip(b"\r\n")
            raw += b" " * (-len(raw) % 80)
        emit_case(path.name, raw)
    for path in sorted([*data.glob("*.fits"), *data.glob("*.fits.gz")]):
        with fits.open(path) as hdus:
            for index, hdu in enumerate(hdus):
                raw = hdu.header.tostring(sep="", padding=False).encode("ascii")
                emit_case(f"{path.name}[{index}]", raw)


if __name__ == "__main__":
    main()
