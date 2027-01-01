# Documentation

The crate `wcslib` is a safe Rust API for the C library
[WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/), which converts between
FITS pixels and world coordinates.

![Your program calls the Rust API in wcslib. Its C shim calls WCSLIB 8.10.
By default wcslib-src builds WCSLIB from a pinned commit on the mirror's
fixes branch.](architecture.svg)

The Rust API checks inputs and owns the C objects. The shim reads and writes
WCSLIB's structs. The [bundled sources](wcslib-fixes.md#how-the-crate-uses-them)
come from a pinned Git submodule.

| To use the crate | |
| --- | --- |
| [Usage](usage.md) | Common tasks with code, and the conventions |
| [Guide](https://docs.rs/wcslib/latest/wcslib/guide/index.html) | More tasks, and tables for users of Astropy and of WCSLIB in C |
| [API reference](https://docs.rs/wcslib) | Every type and function |

| Background | |
| --- | --- |
| [Design](design.md) | The path of a coordinate, and why the API is as it is |
| [Testing](testing.md) | How the crate and the bundled WCSLIB are tested |
| [Validation](validation.md) | What was compared with which paper |
| [Performance](performance.md) | Speed, and how to measure it |
| [WCSLIB and its fixes](wcslib-fixes.md) | The branch with fixes, and how to use a system library |
| [References](references.md) | The papers |
