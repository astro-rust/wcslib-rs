# Compare with Astropy

Cargo skips these ten tests by default. From a checkout with the WCSLIB
submodule initialized, run all ten with [uv](https://docs.astral.sh/uv/).

```sh
uv run --locked cargo test --locked --test 'astropy*' -- --ignored --nocapture
```

The tests use `python` on PATH. The checkout's `uv.lock` selects Astropy 8.0.3
on Python 3.15. The packaged crate includes the tests and scripts but not
the uv project. From an unpacked crate or with another environment, point
`ASTROPY_PYTHON` at a Python executable with Astropy and NumPy installed.

```sh
ASTROPY_PYTHON=/path/to/python cargo test --locked --test 'astropy*' -- --ignored
```

## Test data

The tests use the WCS data installed with Astropy. For `astropy`, `astropy_fix`,
`astropy_front_door`, `astropy_header` and `astropy_lenient`, you can instead set
`ASTROPY_FIXTURES_CHECKOUT` to an Astropy 8.0.3 source checkout.
`astropy_distortion` accepts `ASTROPY_WCS_TEST_DATA` pointing directly at
`astropy/wcs/tests/data`. `astropy_operations` and `astropy_tabular` use the
installed package. `astropy_image` and `astropy_keywords` supply their own inputs.

## Projection tests

Use `--test astropy` in place of `--test 'astropy*'` to run the projection comparison.
The test compares both directions and pixel origins on 33 headers. Astropy's
28 public `TestMaps` inputs cover 27 distinct projection codes. A synthetic
ICRS XPH image with off-centre samples in all four quadrants adds the last of
[WCSLIB 8.10's 28 codes](https://github.com/astro-rust/wcslib-mirror/blob/34ff58fb8566d3b88c53661d54dbe42d51ed9752/C/prj.c#L54-L58).
The other inputs are the ZPN hole, the primary WCS of `2wcses.hdr`, the
locale case and a synthetic swapped-axis TAN header opened with
alternate key `A`. The five headers outside `TestMaps` also check legal
all-space padding and reject a nonblank FITS card after `END`.

The test retains Astropy's `TestMaps` decimal checks. It compares sky
positions within 1e-8 degree by angular separation, pixel positions within
1e-6 pixel per axis, and raw FITS-axis error bits exactly. The summary counts
input projection codes and compared rows, including row errors.

This checks the Rust wrapper against Astropy's interface. Both use WCSLIB
for projection mathematics. The crate's separate analytic tests exercise
known sky positions and malformed inputs independently.

## Other comparisons

`astropy_operations.rs` compares the operations on a whole `Wcs` in the same
environment: sub-images, comparison, mixed solutions, spectral translation and
bounds checks. Run it with `--test astropy_operations`. It uses `3d_cd.hdr` of Astropy
and headers of its own.

`astropy_lenient.rs` compares `Wcs::from_header_bytes_lenient` with
`WCS(header)` on all headers of Astropy's test data. Run it with
`--test astropy_lenient`.

`astropy_image.rs` compares the pixel scales, derivatives, footprints, slices,
axis correlation and pixels of another image of `wcslib::image` with
`astropy.wcs.WCS` and `astropy.wcs.utils`. Run it with `--test astropy_image`.
