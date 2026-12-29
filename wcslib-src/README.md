# wcslib-src

Native linkage for the `wcslib_rust` crate. With `bundled` enabled, compile
part of [WCSLIB 8.10](https://github.com/astro-rust/wcslib-mirror/tree/v8.10)
into a static library. With default features disabled, use an installed
WCSLIB 8.10 or later found through `pkg-config`.

The `wcslib/` Git submodule pins the unmodified WCSLIB 8.10 release.
The crate archive contains the source units required for the wrapper's
celestial FITS WCS and the corresponding Flex sources and generated C.
Building from a Git checkout requires `git submodule update --init`.
The Cargo archive already contains the required files. The build uses a C11
compiler and needs neither Flex nor the upstream configure script.

WCSLIB is copyright Mark Calabretta and licensed under LGPL-3.0-or-later.
The archive includes `wcslib/COPYING` and `wcslib/COPYING.LESSER`.
For combined work distribution, see [LGPL section 4](https://www.gnu.org/licenses/lgpl-3.0.html#section4).
