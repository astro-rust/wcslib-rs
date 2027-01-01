# wcslib-src

Native linkage for the `wcslib_rust` crate. With `bundled` enabled, compile
the C library of WCSLIB 8.10 with fixes into a static library. Its
CFITSIO-dependent `getwcstab.c`, the Fortran wrappers, PGSBOX and the utility
programs are not included. With default features disabled, use an installed
WCSLIB 8.10 or later with the same fixes, found through `pkg-config`.

## Bundled source

The bundled source is **WCSLIB 8.10 plus the fixes listed in
`wcslib/FIXES.md`**. The astro-rust project made these fixes. Mark
Calabretta, the author of WCSLIB, has not reviewed them.

- [Branch `fixes`](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of
  the WCSLIB mirror, which the `wcslib/` Git submodule pins, has one commit per fix.
- [All changes to the release](https://github.com/astro-rust/wcslib-mirror/compare/v8.10...fixes),
  or `git diff v8.10..fixes` in the submodule.

`wcslib_rust` needs these fixes. WCSLIB releases do not have them yet, and the
version number does not tell. To link your own library, build it from the
`fixes` branch and set `WCSLIB_SYSTEM_HAS_FIXES=1`. Without this setting the
build of a system library stops.

The crate archive contains the C sources and headers of the library, with
the Flex sources and the C scanners generated from them.
Building from a Git checkout requires `git submodule update --init`.
The Cargo archive already contains the required files. The build uses a C11
compiler and needs neither Flex nor the upstream configure script.

## License

WCSLIB is copyright Mark Calabretta and licensed under LGPL-3.0-or-later. The
fixes have the same license.
The archive includes `wcslib/COPYING` and `wcslib/COPYING.LESSER`.
For combined work distribution, see [LGPL section 4](https://www.gnu.org/licenses/lgpl-3.0.html#section4).
