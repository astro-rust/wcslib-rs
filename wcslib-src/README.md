# wcslib-src

The C library [WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/) by Mark
Calabretta, built and linked for the crate
[`wcslib_rust`](https://github.com/astro-rust/wcslib_rust). Use that crate for a
Rust API. This one has none.

| Feature | Library |
| --- | --- |
| `bundled` (default) | WCSLIB 8.10 with fixes, compiled from the source in this crate and linked statically. Needs a C11 compiler, neither Flex nor `configure` |
| none | An installed WCSLIB 8.10 or later with the same fixes, found with `pkg-config`. Confirm the fixes with `WCSLIB_SYSTEM_HAS_FIXES=1` |

## The bundled source

It is **WCSLIB 8.10 plus the fixes listed in
[`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/264d898bf6217e781865f93705a392ea6cc04c98/FIXES.md)**.
The astro-rust project made them and is sending them to WCSLIB's author, Mark
Calabretta, who has not reviewed them. This is not a fork: when a release has them,
this crate will use the release.
[About the fixes](https://github.com/astro-rust/wcslib_rust/blob/main/docs/wcslib-fixes.md)

- The branch [`fixes`](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of
  the WCSLIB mirror has one commit per fix.
  [All changes](https://github.com/astro-rust/wcslib-mirror/compare/v8.10...fixes)
- WCSLIB releases do not have them yet, and the version number does not tell. To
  use your own library, build the same commit, as
  [described here](https://github.com/astro-rust/wcslib_rust/blob/main/docs/wcslib-fixes.md#use-a-system-library):

  ```sh
  git clone https://github.com/astro-rust/wcslib-mirror.git
  git -C wcslib-mirror checkout 264d898bf6217e781865f93705a392ea6cc04c98
  ```

- `getwcstab.c`, which needs CFITSIO, the Fortran wrappers, PGSBOX and the utility
  programs are not included. The inputs of WCSLIB's tests are, for the tests of
  `wcslib_rust`.

In a Git checkout, run `git submodule update --init` first.

## License

WCSLIB is copyright Mark Calabretta, with the license LGPL-3.0-or-later. The fixes
have the same license. The texts are in `wcslib/COPYING` and
`wcslib/COPYING.LESSER`. If you distribute a program that contains the library,
see [section 4](https://www.gnu.org/licenses/lgpl-3.0.html#section4).
