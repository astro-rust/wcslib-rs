use std::env;
use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-env-changed=WCSLIB_SYSTEM_HAS_FIXES");
    let bundled = cfg!(feature = "bundled");
    if bundled {
        println!("cargo::metadata=bundled=1");
        println!("cargo::rerun-if-changed=wcslib");
    }

    // The inputs and reference outputs of WCSLIB's own tests, for the tests of
    // wcslib_rust.
    let tests = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("wcslib/C/test");
    println!("cargo::metadata=tests={}", tests.display());

    // Rustdoc needs the metadata above, but no library.
    println!("cargo::rerun-if-env-changed=DOCS_RS");
    if env::var("DOCS_RS").is_ok_and(|value| value == "1") {
        return;
    }

    assert!(
        fixes,
        "wcslib_rust needs a WCSLIB with the fixes listed in wcslib/FIXES.md of wcslib-src. \
         The version number does not tell whether a system library has them. \
         Set WCSLIB_SYSTEM_HAS_FIXES=1 if it was built from such a source tree, \
         or enable the default feature `bundled`."
    );

    let includes = if bundled {
        build_bundled()
    } else {
        // The version number does not tell whether a library has the fixes.
        assert!(
            env::var("WCSLIB_SYSTEM_HAS_FIXES").is_ok_and(|value| value == "1"),
            "wcslib_rust needs WCSLIB 8.10 with the fixes of the branch `fixes` of \
             https://github.com/astro-rust/wcslib-mirror, which no WCSLIB release has yet. \
             Use the default feature `bundled`, or install a library built from this branch \
             and set WCSLIB_SYSTEM_HAS_FIXES=1."
        );
        let emscripten = env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "emscripten");
        pkg_config::Config::new()
            .atleast_version("8.10")
            .statik(emscripten)
            .probe("wcslib")
            .expect("WCSLIB 8.10 or later is required. Set PKG_CONFIG_PATH for custom installs.")
            .include_paths
    };
    println!(
        "cargo::metadata=include={}",
        env::join_paths(includes)
            .expect("WCSLIB include paths")
            .to_string_lossy()
    );
}

fn build_bundled() -> Vec<PathBuf> {
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let c = root.join("wcslib/C");
    assert!(
        c.join("flexed/wcspih.c").is_file(),
        "WCSLIB sources are missing. Run git submodule update --init wcslib-src/wcslib."
    );
    assert!(
        root.join("wcslib/FIXES.md").is_file(),
        "The WCSLIB sources in wcslib-src/wcslib lack the fixes that wcslib_rust needs. \
         Use the commit of the branch `fixes` that the submodule names."
    );

    println!("cargo::rerun-if-changed=wcsconfig.h");
    let units = [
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
    let mut compiler = cc::Build::new();
    compiler
        .std("c11")
        .warnings(false)
        .include(&c)
        .include(&root);
    let msvc = compiler.get_compiler().is_like_msvc();
    let tls = if msvc {
        "__declspec(thread)"
    } else {
        "_Thread_local"
    };
    compiler.define("WCSLIB_TLS", tls);
    if env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        // The shipped Flex scanners use the POSIX read and fileno names.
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
    compiler
        .files(units.map(|unit| c.join(unit)))
        .compile("wcs");
    if env::var("CARGO_CFG_TARGET_FAMILY")
        .is_ok_and(|family| family.split(',').any(|f| f == "unix"))
    {
        println!("cargo::rustc-link-lib=m");
    }
    vec![c, root]
}
