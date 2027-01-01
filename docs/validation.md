# Validation

What the numbers of this crate were compared with, and how to repeat it.

| Source | Independent of WCSLIB | Command | Result |
| --- | --- | --- | --- |
| [The papers](#the-papers) | yes | `uv run --locked python validation/compare.py` | 72 cases pass |
| [Astropy](#astropy) | only its SIP code | `uv run --locked cargo test --locked --test 'astropy*' -- --ignored` | 10 tests pass |
| [The crate's tests](#the-crates-tests) | some | `cargo test --locked --workspace` | 371 tests pass at `d3a0008` |

Results of 1 January 2027 with WCSLIB `9e2b5a672`, on macOS
(ARM) and Linux (x86-64). The differences below are the larger of the two.

## The papers

[`validation/reference.py`](../validation/reference.py) evaluates the
[papers](references.md) in Python. It contains no code of WCSLIB and has the
equation numbers in its comments. `compare.py` gives it each header in
`validation/headers` and compares the crate in both directions. For celestial
axes it measures the angular separation on the sky in the forward direction
and the distance in the projection plane in the inverse direction. Both have
a tolerance of 1e-9 degrees (3.6 microarcseconds).

For each other axis, the script divides the absolute difference by the largest
absolute reference value on that axis in the case. It uses world values in the
forward direction and intermediate coordinates in the inverse direction. The
tolerance for this ratio is 1e-9.

| Defined in | Cases | Largest difference |
| --- | --- | ---: |
| Paper I | Linear axes, `PCi_j`, `CDi_j`, a cube with the latitude first | 1.3e-11 |
| Paper II, 5.1 | AZP, SZP, TAN, STG, SIN (also slant), ARC, ZPN, ZEA, AIR | 4.6e-11 |
| Paper II, 5.2 and 5.3 | CYP, CEA, CAR, MER, SFL, PAR, MOL, AIT | 1.4e-11 |
| Paper II, 5.4 and 5.5 | COP, COE, COD, COO, BON, PCO, cones north and south | 6.1e-12 |
| Paper II, 5.6 | TSC, QSC | 1.3e-13 |
| HEALPix and XPH papers | HPX with 4 and 6 facets around the pole, XPH | 1.0e-13 |
| Paper II, 2 and 6.1 | `LONPOLE`, `LATPOLE`, `PVi_0` to `PVi_4`, a reference point at either pole, `CROTAi` | 9.6e-13 |
| Paper III | `-LOG`, WAVE-F2W, VOPT-F2W, VELO-F2V, FREQ-W2F, VRAD-V2F | 2.9e-14 |
| SIP, TPV | Cubic SIP, all 40 terms of TPV | 1.1e-13 |
| TNX, ZPX | Chebyshev, Legendre and simple polynomials | 4.0e-12 |
| Draft distortion paper | Polynomial before and after the matrix, DSS plates north and south | 1.2e-13 |

The script prints the largest difference in each direction for each case.

To add a case, put a header with one card per line into `validation/headers`. Its
first `COMMENT` names the section of the paper.

## Astropy

Astropy calls WCSLIB too, so this tests the wrapper and not the mathematics. SIP is
the exception: Astropy has its own code for it. The tests cover 33 headers with 28
projections, distortions, repairs, operations and header output. See
[`tests/astropy`](../tests/astropy/README.md).

## The crate's tests

Some tests in `tests/` repeat WCSLIB's own test programs through the Rust interface,
with their numbers and tolerances. Others check equations directly, including
the [grism equation](../tests/spectral.rs) and [tabular interpolation](../tests/tabular.rs)
from Paper III.

## Outside the Python comparison

| What | Why |
| --- | --- |
| CSC | Its two directions are separate approximations, which differ by more than the tolerance |
| HPX with `PVi_2` other than 3 | Not in the version of the paper that was used |
| `-TAB` axes, grisms, wavelengths in air, energies, redshift | Not in the reference |
| The inverse coefficients of SIP (`AP_p_q`, `BP_p_q`) | Not in the reference |
| Time axes | The reference has no cases for linear or tabular time coordinates |
| `CUBEFACE`, auxiliary variables of Polynomial | Not in the reference |
| Poles, edges and limits of a projection, points outside it | Not sampled: rounding dominates there |
| Distorted images beyond one degree from the reference point | Not sampled |
| Windows, WebAssembly | `compare.py` was not run there. The tests were |
