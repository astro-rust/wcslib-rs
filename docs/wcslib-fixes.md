# WCSLIB and its fixes

The tests of this crate and comparisons with other programs found defects in
WCSLIB 8.10. They are fixed in C, in the branch
[`fixes`](https://github.com/astro-rust/wcslib-mirror/tree/fixes) of a mirror of
WCSLIB.

| Question | Answer |
| --- | --- |
| What is the branch? | WCSLIB 8.10 and one commit per fix. [All changes](https://github.com/astro-rust/wcslib-mirror/compare/v8.10...fixes) |
| Is it a fork? | No. It is a side branch that ends when a WCSLIB release has the fixes |
| Who made the fixes? | The astro-rust project, with the help of AI coding agents, as the commits say. WCSLIB's author, Mark Calabretta, has not reviewed them |
| Does he get them? | Yes, they are being sent to him. The column "Upstream status" of [`FIXES.md`](https://github.com/astro-rust/wcslib-mirror/blob/fixes/FIXES.md) says which were reported |
| Do results change? | Some do. `FIXES.md` ends with the changes that existing programs may notice |
| How were they checked? | See [testing](testing.md#how-wcslib-was-tested) |
| Where is the original? | At the [home page of WCSLIB](https://www.atnf.csiro.au/computing/software/wcs/), and in the mirror at the tag [`v8.10`](https://github.com/astro-rust/wcslib-mirror/tree/v8.10) |

## How the crate uses them

The crate `wcslib-src` has the branch as a Git submodule and compiles it. The
version number of the library stays 8.10, so it does not tell whether a library
has the fixes. In Rust, `wcslib_rust::library().bundled` does.

## Use a system library

WCSLIB releases do not have the fixes yet. Build the commit that this crate is
tested with:

```sh
git clone https://github.com/astro-rust/wcslib-mirror.git
cd wcslib-mirror
git checkout 264d898bf6217e781865f93705a392ea6cc04c98
./configure --prefix="$HOME/wcslib" --disable-fortran --disable-flex \
    --without-pgplot --without-cfitsio
make && make install
```

Do not build it with `WCSTRIG_MACRO`, which loses exact values at multiples of 90°.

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

The program must find the shared library when it runs:

| System | How |
| --- | --- |
| Linux | `LD_LIBRARY_PATH="$HOME/wcslib/lib"`, or an rpath: `RUSTFLAGS="-C link-arg=-Wl,-rpath,$HOME/wcslib/lib" cargo run` |
| macOS | `DYLD_LIBRARY_PATH="$HOME/wcslib/lib"`, and start the built program itself, because `cargo run` may not pass this variable on. Or an rpath, with the two commands below |

```sh
install_name_tool -id @rpath/libwcs.8.dylib "$HOME/wcslib/lib/libwcs.8.dylib"
RUSTFLAGS="-C link-arg=-Wl,-rpath,$HOME/wcslib/lib" cargo run
```
