"""Print every attribute of Astropy's ``Wcsprm`` for the opt-in Rust test.

Read header cards from standard input. For each alternate key given as an
argument (``-`` for the primary WCS) print one line per attribute before and
after ``set()``. Floats are printed as hexadecimal bit patterns.
"""

import math
import struct
import sys
from types import GetSetDescriptorType

import astropy
import numpy as np
from astropy.wcs import Wcsprm
from astropy.wcs.wcs import WCSLIB_VERSION

# Lookup tables have their own tests, and _unit_scaling belongs to Astropy.
SKIPPED = {"tab", "wtb", "_unit_scaling"}
# Attributes that hold no values before set(), or call it.
DERIVED = {
    *("axis_types", "cel", "cel_offset", "cubeface", "imgpix_matrix", "lat", "lattyp"),
    *("lng", "lngtyp", "phi0", "piximg_matrix", "spec", "theta0"),
}
CELESTIAL = ("offset", "phi0", "theta0", "ref", "latpreq", "isolat")
PROJECTION = (
    *("r0", "phi0", "theta0", "x0", "y0", "name", "code", "simplezen"),
    *("equiareal", "conformal", "global_projection", "divergent"),
)


def attributes(value: object) -> list[str]:
    members = vars(type(value)).items()
    return sorted(k for k, v in members if isinstance(v, GetSetDescriptorType))


def text(value: object) -> str:
    if value is None:
        return "none"
    if isinstance(value, (bool, int, np.integer)):
        return str(int(value))
    if isinstance(value, float):
        return "none" if math.isnan(value) else struct.pack(">d", value).hex()
    if isinstance(value, np.ndarray):
        return "|".join(text(item) for item in value.ravel().tolist())
    if isinstance(value, str):
        return value
    return "|".join(str(item) for item in value)


def emit(prefix: str, value: object, names: list[str]) -> None:
    for name in names:
        try:
            item = getattr(value, name)
        except AttributeError:
            # Another form of the matrix is in use.
            continue
        except AssertionError as error:
            # WCSLIB stores no matrices if PC is the unit matrix.
            if name not in {"imgpix_matrix", "piximg_matrix"}:
                raise RuntimeError(name) from error
            continue
        print(f"{prefix}{name}={text(item)}")


def main() -> None:
    print(f"Astropy {astropy.__version__} / WCSLIB {WCSLIB_VERSION}")
    header = sys.stdin.buffer.read()
    for argument in sys.argv[1:]:
        key = argument.replace("-", " ")
        wcs = Wcsprm(header=header, key=key, relax=False)
        names = [name for name in attributes(wcs) if name not in SKIPPED]
        given = [name for name in names if name not in {*DERIVED, "aux"}]
        emit(f"{argument} given ", wcs, given)
        emit(f"{argument} given aux.", wcs.aux, attributes(wcs.aux))

        wcs.set()
        names = [name for name in names if name not in {"aux", "cel"}]
        emit(f"{argument} set ", wcs, names)
        emit(f"{argument} set aux.", wcs.aux, attributes(wcs.aux))
        cel, prj = wcs.cel, wcs.cel.prj
        emit(f"{argument} set cel.", cel, list(CELESTIAL))
        print(f"{argument} set cel.euler={text(cel.euler[:3])}")
        emit(f"{argument} set prj.", prj, list(PROJECTION))
        first, count = divmod(prj.pvrange, 100)
        print(f"{argument} set prj.pv={text(prj.pv[first : first + count])}")


if __name__ == "__main__":
    main()
