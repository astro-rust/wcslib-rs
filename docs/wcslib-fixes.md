# WCSLIB and its fixes

The crate bundles WCSLIB 8.10 with fixes, kept on the branch
[`fixes`](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of a mirror.

| Question | Answer |
| --- | --- |
| What is the branch? | WCSLIB 8.10 and one commit per fix. [All changes](https://github.com/astro-rust/wcslib-mirror/compare/v8.10...fixes) |
| Who made the fixes? | The astro-rust project, with the help of AI coding agents, as the commits say. WCSLIB's author, Mark Calabretta, has not reviewed them |
| Does he get them? | Yes, they are being sent to him. The branch ends when a release has them |
| Do results change? | Some do. [`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/9e2b5a672e3f13666caadcaf0a1880948c1a79c1/FIXES.md) ends with the changes that existing programs may notice |
| Where is the original? | At the [home page of WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/), and in the mirror at the tag [`v8.10`](https://github.com/astro-rust/wcslib-mirror/tree/v8.10) |

## How the crate uses them

The crate `wcslib-src` has the branch as a Git submodule and compiles it. The
version number of the library stays 8.10, so it does not tell whether a library
has the fixes. In Rust, `wcslib_rust::library().bundled` tells whether the bundled
library is in use.

## Use a system library

WCSLIB releases do not have the fixes yet. Build the commit that this crate is
tested with:

```sh
git clone https://github.com/astro-rust/wcslib-mirror.git
cd wcslib-mirror
git checkout 9e2b5a672e3f13666caadcaf0a1880948c1a79c1
touch configure  # Otherwise make may run it again, without these options
./configure --prefix="$HOME/wcslib" --disable-fortran --disable-flex \
    --without-pgplot --without-cfitsio
make && make install
```

The crate is tested without `WCSTRIG_MACRO`.

Turn off the bundled library in the `Cargo.toml` of your program. Every crate that
depends on `wcslib_rust` has to do so.

```toml
wcslib_rust = { version = "0.1", default-features = false }
```

Then build your program. The second variable confirms the fixes.

```sh
export PKG_CONFIG_PATH="$HOME/wcslib/lib/pkgconfig" WCSLIB_SYSTEM_HAS_FIXES=1
cargo build
```

The program must find the shared library when it runs. An rpath does this. The first
command is for macOS only.

```sh
install_name_tool -id @rpath/libwcs.8.dylib "$HOME/wcslib/lib/libwcs.8.dylib"
RUSTFLAGS="-C link-arg=-Wl,-rpath,$HOME/wcslib/lib" cargo run
```
