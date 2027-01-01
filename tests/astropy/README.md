# Opt-in Astropy conformance

With [uv](https://docs.astral.sh/uv/) installed, run from the wrapper checkout:

```sh
uv run --locked cargo test --locked --test astropy -- --ignored --nocapture
```

This creates the project's Python 3.15 environment with Astropy 8.0.3. To use
another environment, run Cargo directly and set `ASTROPY_PYTHON` to its Python
executable. The test uses Astropy's installed WCS
test data. If your installation omits it, set `ASTROPY_FIXTURES_CHECKOUT` to a
local Astropy 8.0.3 source checkout. The test downloads no data. Cargo's normal
test run skips it.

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

`astropy_operations.rs` compares the operations on a whole `Wcs` in the same
environment: sub-images, comparison, mixed solutions, spectral translation and
bounds checks. Run it with `--test astropy_operations`. It uses `3d_cd.hdr` of Astropy
and headers of its own.

`astropy_lenient.rs` compares `Wcs::from_header_bytes_lenient` with
`WCS(header)` on all headers of Astropy's test data. Run it with
`--test astropy_lenient`.

`astropy_image.rs` compares the pixel scales, derivatives, footprints, slices,
axis correlation and pixels of another image of `wcslib_rust::image` with
`astropy.wcs.WCS` and `astropy.wcs.utils`. Run it with `--test astropy_image`.
