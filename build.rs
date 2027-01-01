//! Compiles the C shim in `src/shim` against the headers of the WCSLIB that
//! `wcslib-src` has built or found.

use std::env;
use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=src/shim");
    println!("cargo::rerun-if-env-changed=DOCS_RS");

    // Another crate can turn on the feature of wcslib-src, so the feature of
    // this crate does not tell which library is linked.
    println!("cargo::rustc-check-cfg=cfg(wcslib_bundled)");
    let bundled = env::var_os("DEP_WCS_BUNDLED").is_some();
    if bundled {
        println!("cargo::rustc-cfg=wcslib_bundled");
    }
    // Read by tests/common/mod.rs.
    println!(
        "cargo::rustc-env=WCSLIB_TEST_DIR={}",
        env::var("DEP_WCS_TESTS").expect("wcslib-src gives the directory of WCSLIB's tests")
    );

    // Rustdoc can render the API without linking its C implementation.
    if env::var("DOCS_RS").is_ok_and(|value| value == "1") {
        return;
    }
    if let Err(error) = compile_shim() {
        let hint = if bundled {
            "It needs a C11 compiler, such as GCC, Clang or the Build Tools for Visual Studio. \
             The variable CC selects another one."
        } else {
            "It needs a C11 compiler, and the headers of WCSLIB 8.10 with the fixes of \
             https://github.com/astro-rust/wcslib-mirror/tree/fixes. If the output above names \
             WCSHDRERR_BAD_NAXIS, the installed library does not have them: see \
             https://github.com/astro-rust/wcslib-rs/blob/main/docs/wcslib-fixes.md#use-a-system-library, or use the default \
             feature `bundled`."
        };
        panic!("could not compile the C part of wcslib_rust. {hint}\n\n{error}");
    }
}

fn compile_shim() -> Result<(), cc::Error> {
    let includes = env::var_os("DEP_WCS_INCLUDE").expect("wcslib-src gives the include paths");
    let mut compiler = cc::Build::new();
    compiler
        .std("c11")
        .warnings(true)
        .extra_warnings(true)
        .includes(env::split_paths(&includes))
        .files(c_files(Path::new("src/shim")));
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        // Keep the deprecated name wcsset of the Windows C library out.
        compiler
            .define("_CRT_DECLARE_NONSTDC_NAMES", "0")
            .define("NO_OLDNAMES", None);
    }
    compiler.try_compile("wcslib_rust_shim")
}

/// The C files of a directory, in an order that does not depend on the system.
fn c_files(directory: &Path) -> Vec<PathBuf> {
    let mut files: Vec<_> = directory
        .read_dir()
        .expect("the directory of the C shim exists")
        .map(|entry| {
            entry
                .expect("the directory of the C shim is readable")
                .path()
        })
        .filter(|path| path.extension().is_some_and(|extension| extension == "c"))
        .collect();
    files.sort();
    files
}
