"""Write what Astropy finds in its test headers for the opt-in Rust test.

Uses the extension module below `astropy.wcs.WCS`, which passes headers to
WCSLIB unchanged.
"""

import os
import warnings
from pathlib import Path

from astropy import wcs
from astropy.wcs import _wcs

TABLES = {"chandra-pixlist-wcs.hdr"}
# Without WCSHDR_AUXIMG a table does not inherit these from the image header.
NOT_INHERITED = (b"DATE-OBS", b"MJD-OBS ", b"RADESYS ")


def read_header(path: Path) -> bytes | None:
    raw = path.read_bytes().replace(b"\r", b"")
    if b"\n" in raw.rstrip(b"\n"):
        raw = b"".join(line.ljust(80) for line in raw.splitlines())
    raw = raw.rstrip(b"\n")
    raw = raw.rstrip(b" ")  # WCSLIB rejects the END card if padding follows it.
    raw += b" " * (-len(raw) % 80)
    printable = all(0x20 <= byte < 0x7F for byte in raw)
    return raw if printable else None


def reorder(raw: bytes) -> bytes:
    """Move the cards that a table does not inherit to the end.

    The WCSLIB of Astropy does not read the inherited ones after them.
    """
    cards = [raw[start : start + 80] for start in range(0, len(raw), 80)]
    return b"".join(sorted(cards, key=lambda card: card.startswith(NOT_INHERITED)))


def count_rejected(raw: bytes, keysel: int) -> int:
    """Count the warnings of a parser run that rejects non-standard cards."""
    with warnings.catch_warnings(record=True) as caught:
        warnings.simplefilter("always")
        try:
            _wcs.Wcsprm(header=raw, keysel=keysel)
        except KeyError, wcs.WcsError:
            pass  # The header has no primary WCS.
    return len(caught)


def describe(name: str, raw: bytes, keysel: int) -> None:
    print("header", name, int(keysel >= 0), count_rejected(raw, keysel), raw.hex())
    for relax in (wcs.WCSHDR_none, wcs.WCSHDR_all):
        with warnings.catch_warnings():
            warnings.simplefilter("ignore")
            found = _wcs.find_all_wcs(raw, relax, keysel)
        print("found", int(relax == wcs.WCSHDR_all))
        for item in found:
            columns = ",".join(map(str, item.colax))
            key = item.alt.strip() or "-"
            try:
                text = item.to_header(wcs.WCSHDO_safe | wcs.WCSHDO_P17).encode()
            except ValueError:
                text = b""  # The values are not a valid WCS.
            print("wcs", key, item.naxis, item.colnum, columns, text.hex() or "-")


def main() -> None:
    checkout = os.environ.get("ASTROPY_FIXTURES_CHECKOUT")
    data = (
        Path(checkout) / "astropy" / "wcs" / "tests" / "data"
        if checkout
        else Path(wcs.__file__).parent / "tests" / "data"
    )
    for path in sorted(data.glob("**/*.hdr")):
        raw = read_header(path)
        if raw is None:
            continue
        describe(path.name, raw, -1)
        if path.name in TABLES:
            describe(path.name, reorder(raw), 0)
            print("original", path.name, raw.hex())


if __name__ == "__main__":
    main()
