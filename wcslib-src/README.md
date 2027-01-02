# wcslib-src

The C library [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) by Mark
Calabretta, built and linked for the crate
[`wcslib`](https://github.com/astro-rust/wcslib-rs). Use that crate for a
Rust API. This one has none.

| Feature | Library |
| --- | --- |
| `bundled` (default) | WCSLIB 8.10 with fixes, compiled from the source in this crate and linked statically. Needs a C11 compiler, neither Flex nor `configure` |
| none | An installed WCSLIB 8.10 or later with the same fixes, found with `pkg-config`. Confirm the fixes with `WCSLIB_SYSTEM_HAS_FIXES=1` |

## The bundled source

The version of this crate is its own, not that of WCSLIB.

| `wcslib-src` | WCSLIB |
| --- | --- |
| 0.1.0 | [8.10 with fixes](https://github.com/astro-rust/wcslib-mirror/tree/3c8207416193bf4f6ab159b4aafe0b6474c7f5c5) |

The AI coding agents Claude and Codex wrote the fixes for astro-rust. We ran
WCSLIB's tests. No human, including WCSLIB's author Mark Calabretta, has
reviewed the full patch set.

We proposed the fixes to Mark Calabretta on 1 January 2027. See
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md#upstream-status)
for the current status and [About the fixes](https://github.com/astro-rust/wcslib-rs/blob/main/docs/wcslib-fixes.md)
for how the crate uses them.

To use your own library, [build the same commit](https://github.com/astro-rust/wcslib-rs/blob/main/docs/wcslib-fixes.md#use-a-system-library).

In a Git checkout, run `git submodule update --init` first.

## License

WCSLIB is copyright Mark Calabretta, with the license LGPL-3.0-or-later. The fixes
have the same license. The texts are in `wcslib/COPYING` and
`wcslib/COPYING.LESSER`. If you distribute a program that contains the library,
see [section 4](https://www.gnu.org/licenses/lgpl-3.0.html#section4).
