# Validation

What the numbers of this crate were compared with, and how to repeat it.

| Source | Independent of WCSLIB | Command | Result |
| --- | --- | --- | --- |
| [The papers](#the-papers) | yes | `uv run --locked python validation/compare.py` | 57 cases pass |
| [Astropy](#astropy) | only its SIP code | `uv run --locked cargo test --locked --test 'astropy*' -- --ignored` | 10 tests pass |
| [WCSLIB's test programs](#wcslibs-test-programs) | no | `cargo test --locked --workspace` | 332 tests pass |

Results of 1 January 2027 at commit `bbff1e9` with WCSLIB `264d898bf`, on macOS
(ARM) and Linux (x86-64). The differences below are the larger of the two.

## The papers

[`validation/reference.py`](../validation/reference.py) evaluates the
[papers](references.md) in Python. It contains no code of WCSLIB and has the
equation numbers in its comments. `compare.py` gives it each header in
`validation/headers`, and compares the crate in both directions. The tolerance is
1e-9 degrees (3.6 micro-arcseconds) for every case.

| Defined in | Cases | Largest difference |
| --- | --- | ---: |
| Paper I | Linear axes, `PCi_j`, `CDi_j`, a cube with the latitude first | 1.3e-11 |
| Paper II, 5.1 | AZP, SZP, TAN, STG, SIN (also slant), ARC, ZPN, ZEA, AIR | 1.4e-11 |
| Paper II, 5.2 and 5.3 | CYP, CEA, CAR, MER, SFL, PAR, MOL, AIT | 1.4e-11 |
| Paper II, 5.4 and 5.5 | COP, COE, COD, COO, BON, PCO | 3.7e-12 |
| Paper II, 5.6 | TSC, QSC | 1.3e-13 |
| HEALPix and XPH papers | HPX with 4 and 6 facets around the pole, XPH | 1.2e-13 |
| Paper II, 2 and 6.1 | `LONPOLE`, `LATPOLE`, `PVi_0` to `PVi_4`, a reference point at a pole, `CROTAi` | 9.6e-13 |
| Paper III | `-LOG`, WAVE-F2W, VOPT-F2W, VELO-F2V, FREQ-W2F, VRAD-V2F | 2.9e-14 |
| SIP, TPV | Cubic SIP, all 40 terms of TPV | 9.7e-14 |
| TNX, ZPX | Chebyshev, Legendre and simple polynomials | 4.0e-12 |
| Draft distortion paper | Polynomial before and after the matrix, DSS plates north and south | 1.2e-13 |

Differences are in degrees. On axes that are not celestial they are relative to the
largest value. The script prints one row per case.

To add a case, put a header with one card per line into `validation/headers`. Its
first `COMMENT` names the section of the paper.

## Astropy

Astropy calls WCSLIB too, so this tests the wrapper and not the mathematics. SIP is
the exception: Astropy has its own code for it. The tests cover 33 headers with 28
projections, distortions, repairs, operations and header output. See
[`tests/astropy`](../tests/astropy/README.md).

## WCSLIB's test programs

The tests in `tests/` repeat WCSLIB's own test programs through the Rust interface,
with their numbers and tolerances. How the fixes in the bundled WCSLIB were checked
is described in
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md#how-the-fixes-were-checked).

## Not validated against the papers

| What | Why |
| --- | --- |
| CSC | Its two directions are separate approximations, which differ by more than the tolerance |
| HPX with `PVi_2` other than 3 | Not in the version of the paper that was used |
| `-TAB` axes, grisms, wavelengths in air, energies, redshift | Not in the reference |
| Time axes | Paper IV adds keywords, not formulas. The axes are linear |
| `CUBEFACE`, auxiliary variables of Polynomial | Not in the reference |
| Poles, edges and limits of a projection, points outside it | Not sampled: rounding dominates there |
| Distorted images beyond one degree from the reference point | Not sampled |
| Windows, WebAssembly | `compare.py` was not run there. The tests were |
