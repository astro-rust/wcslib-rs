# Documentation

`wcslib_rust` converts between the pixels of a FITS file and positions on the sky,
frequencies and times. The mathematics is done by the C library
[WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/). This crate gives it a
safe Rust API. It is experimental, and [feedback](../CONTRIBUTING.md) is welcome.

```mermaid
flowchart TB
    app["Your program"]
    api["Crate wcslib_rust: safe Rust API<br/>checks input, owns the memory"]
    shim["Crate wcslib_rust: C shim<br/>reads and writes WCSLIB's structs"]
    lib["Crate wcslib-src: WCSLIB 8.10 with fixes<br/>the coordinate mathematics"]
    branch["Branch fixes of the WCSLIB mirror"]
    app --> api --> shim --> lib
    branch -. "Git submodule" .-> lib
```

| To use the crate | |
| --- | --- |
| [Usage](usage.md) | Common tasks with code, and the conventions |
| [Guide](https://docs.rs/wcslib_rust/latest/wcslib_rust/guide/index.html) | More tasks, and tables for users of Astropy and of WCSLIB in C |
| [API reference](https://docs.rs/wcslib_rust) | Every type and function |

| Background | |
| --- | --- |
| [Design](design.md) | The path of a coordinate, and why the API is as it is |
| [Testing](testing.md) | How the crate and WCSLIB were tested, with fuzzing |
| [Validation](validation.md) | What was compared with which paper |
| [Performance](performance.md) | Speed, and how to measure it |
| [WCSLIB and its fixes](wcslib-fixes.md) | What is fixed, and how to use a system library |
| [References](references.md) | The papers |
