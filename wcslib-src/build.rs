//! Builds the bundled WCSLIB, or finds an installed one.
//!
//! Metadata for the build script of the crate `wcslib`:
//!
//! | Variable | Value |
//! | --- | --- |
//! | `DEP_WCS_INCLUDE` | Include paths of the headers |
//! | `DEP_WCS_BUNDLED` | 1 for the bundled library, otherwise missing |
//! | `DEP_WCS_TESTS` | Directory with the input and output of WCSLIB's own tests |

use std::env;
use std::path::{Path, PathBuf};

/// The C files of the library, without `getwcstab.c`, which needs CFITSIO.
const SOURCES: [&str; 22] = [
    "cel.c",
    "dis.c",
    "lin.c",
    "log.c",
    "prj.c",
    "spc.c",
    "sph.c",
    "spx.c",
    "tab.c",
    "wcs.c",
    "wcserr.c",
    "wcsfix.c",
    "wcshdr.c",
    "wcsprintf.c",
    "wcstrig.c",
    "wcsunits.c",
    "wcsutil.c",
    "flexed/fitshdr.c",
    "flexed/wcsbth.c",
    "flexed/wcspih.c",
    "flexed/wcsulex.c",
    "flexed/wcsutrn.c",
];

fn main() {
    println!("cargo::rerun-if-env-changed=WCSLIB_SYSTEM_HAS_FIXES");
    println!("cargo::rerun-if-env-changed=DOCS_RS");
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("Cargo sets it"));
    let bundled = cfg!(feature = "bundled");
    if bundled {
        println!("cargo::metadata=bundled=1");
        println!("cargo::rerun-if-changed=wcslib");
        println!("cargo::rerun-if-changed=wcsconfig.h");
    }
    println!(
        "cargo::metadata=tests={}",
        root.join("wcslib/C/test").display()
    );

    // Rustdoc needs the metadata above, but no library.
    if env::var("DOCS_RS").is_ok_and(|value| value == "1") {
        return;
    }
    let includes = if bundled {
        build_bundled(&root)
    } else {
        find_installed()
    };
    println!(
        "cargo::metadata=include={}",
        env::join_paths(includes)
            .expect("an include path of WCSLIB contains the separator of a path list")
            .to_string_lossy()
    );
}

/// Link the library that pkg-config finds, and return its include paths.
fn find_installed() -> Vec<PathBuf> {
    // The version number does not tell whether a library has the fixes.
    assert!(
        env::var("WCSLIB_SYSTEM_HAS_FIXES").is_ok_and(|value| value == "1"),
        "The crate wcslib needs WCSLIB 8.10 with the fixes of the branch `fixes` of \
         https://github.com/astro-rust/wcslib-mirror, which no WCSLIB release has yet. \
         Use the default feature `bundled`, or install a library built from this branch \
         and set WCSLIB_SYSTEM_HAS_FIXES=1. The commands are in \
         https://github.com/astro-rust/wcslib-rs/blob/main/docs/wcslib-fixes.md#use-a-system-library"
    );
    pkg_config::Config::new()
        .atleast_version("8.10")
        .statik(target_is("CARGO_CFG_TARGET_OS", "emscripten"))
        .probe("wcslib")
        .unwrap_or_else(|error| {
            panic!(
                "pkg-config did not find WCSLIB 8.10 or later. Set PKG_CONFIG_PATH to the \
                 directory of its wcslib.pc, or use the default feature `bundled`.\n\n{error}"
            )
        })
        .include_paths
}

/// Compile the bundled library, and return its include paths.
fn build_bundled(root: &Path) -> Vec<PathBuf> {
    let sources = root.join("wcslib/C");
    assert!(
        sources.join("flexed/wcspih.c").is_file(),
        "The WCSLIB sources are missing. In a clone of the repository wcslib-rs, run \
         git submodule update --init"
    );
    assert!(
        root.join("wcslib/FIXES.md").is_file(),
        "The WCSLIB sources in wcslib-src/wcslib lack the fixes that the crate wcslib needs. \
         Use the commit of the branch `fixes` that the submodule names."
    );

    let includes = vec![sources.clone(), root.to_owned()];
    if let Err(error) = compile(&sources, &includes) {
        panic!(
            "could not compile WCSLIB. It needs a C11 compiler, such as GCC, Clang or the \
             Build Tools for Visual Studio. The variable CC selects another one.\n\n{error}"
        );
    }
    if target_is("CARGO_CFG_TARGET_FAMILY", "unix") {
        println!("cargo::rustc-link-lib=m");
    }
    includes
}

fn compile(sources: &Path, includes: &[PathBuf]) -> Result<(), cc::Error> {
    let mut compiler = cc::Build::new();
    compiler
        .std("c11")
        .warnings(false)
        .includes(includes)
        .files(SOURCES.map(|source| sources.join(source)));
    let msvc = compiler.try_get_compiler()?.is_like_msvc();
    let thread_local = if msvc {
        "__declspec(thread)"
    } else {
        "_Thread_local"
    };
    compiler.define("WCSLIB_TLS", thread_local);
    if target_is("CARGO_CFG_TARGET_OS", "windows") {
        // The Flex scanners use the POSIX names read and fileno.
        compiler
            .define("_CRT_DECLARE_NONSTDC_NAMES", "0")
            .define("NO_OLDNAMES", None)
            .define("YY_NO_UNISTD_H", None)
            .define("read", "_read")
            .define("fileno", "_fileno");
        if msvc {
            compiler
                .flag("/FIio.h")
                .define("_CRT_SECURE_NO_WARNINGS", None);
        } else {
            compiler.flag("-include").flag("io.h");
        }
    }
    compiler.try_compile("wcs")
}

/// Whether a `CARGO_CFG_*` variable, a list with commas, has this value.
fn target_is(variable: &str, value: &str) -> bool {
    env::var(variable).is_ok_and(|values| values.split(',').any(|item| item == value))
}
