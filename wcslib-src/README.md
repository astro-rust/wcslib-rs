# wcslib-src

The C library [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) by Mark
Calabretta, built and linked for the crate
[`wcslib_rust`](https://github.com/astro-rust/wcslib-rs). Use that crate for a
Rust API. This one has none.

| Feature | Library |
| --- | --- |
| `bundled` (default) | WCSLIB 8.10 with fixes, compiled from the source in this crate and linked statically. Needs a C11 compiler, neither Flex nor `configure` |
| none | An installed WCSLIB 8.10 or later with the same fixes, found with `pkg-config`. Confirm the fixes with `WCSLIB_SYSTEM_HAS_FIXES=1` |

## The bundled source

The version of this crate is its own, not that of WCSLIB.

| `wcslib-src` | WCSLIB |
| --- | --- |
| 0.1.0 | 8.10 with fixes |

It is **WCSLIB 8.10 plus the fixes listed in
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/264d898bf6217e781865f93705a392ea6cc04c98/FIXES.md)**.
The astro-rust project made them and is sending them to WCSLIB's author, Mark
Calabretta, who has not reviewed them. This is not a fork: when a release has them,
this crate will use the release.
[About the fixes](https://github.com/astro-rust/wcslib_rust/blob/main/docs/wcslib-fixes.md)

To use your own library, [build the same commit](https://github.com/astro-rust/wcslib_rust/blob/main/docs/wcslib-fixes.md#use-a-system-library).

In a Git checkout, run `git submodule update --init` first.

## License

WCSLIB is copyright Mark Calabretta, with the license LGPL-3.0-or-later. The fixes
have the same license. The texts are in `wcslib/COPYING` and
`wcslib/COPYING.LESSER`. If you distribute a program that contains the library,
see [section 4](https://www.gnu.org/licenses/lgpl-3.0.html#section4).
