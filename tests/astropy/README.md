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

The test compares both directions and pixel origins for Astropy's 28 public
`TestMaps` headers, the ZPN hole, the primary WCS of the two-key header and
the locale case. It retains the original `TestMaps` decimal checks and
compares sky positions within 1e-8 degree by angular separation, pixel
positions within 1e-6 pixel per axis, and raw FITS-axis error bits exactly.
The last three headers also check legal all-space padding and reject a
nonblank FITS card after `END`.

This checks the Rust wrapper against Astropy's interface. Both use WCSLIB
for projection mathematics. The crate's separate analytic tests exercise
known sky positions and malformed inputs independently.
