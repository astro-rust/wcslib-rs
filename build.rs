fn main() {
    println!("cargo::rerun-if-changed=src/shim");
    println!("cargo::rerun-if-env-changed=DOCS_RS");
    // Set for a WCSLIB that validates header parameters itself, which the
    // build script of wcslib-src reports.
    println!("cargo::rustc-check-cfg=cfg(wcslib_fixes)");
    if std::env::var_os("DEP_WCS_FIXES").is_some() {
        println!("cargo::rustc-cfg=wcslib_fixes");
    }
    // Another crate can turn on the feature of wcslib-src, so the feature of
    // this crate does not tell which library is linked.
    println!("cargo::rustc-check-cfg=cfg(wcslib_bundled)");
    if std::env::var_os("DEP_WCS_BUNDLED").is_some() {
        println!("cargo::rustc-cfg=wcslib_bundled");
    }
    // Read by tests/common/mod.rs.
    println!(
        "cargo::rustc-env=WCSLIB_TEST_DIR={}",
        std::env::var("DEP_WCS_TESTS").expect("directory of WCSLIB's tests")
    );
    // Rustdoc can render the API without linking its C implementation.
    if std::env::var("DOCS_RS").is_ok_and(|value| value == "1") {
        return;
    }

    let includes = std::env::var_os("DEP_WCS_INCLUDE").expect("WCSLIB include paths");
    let mut shims: Vec<_> = std::fs::read_dir("src/shim")
        .expect("src/shim directory")
        .map(|entry| entry.expect("src/shim entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "c"))
        .collect();
    shims.sort();
    let mut compiler = cc::Build::new();
    compiler
        .includes(std::env::split_paths(&includes))
        .files(shims)
        .std("c11");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        // Keep the Windows CRTs' deprecated wide-string wcsset alias out.
        compiler
            .define("_CRT_DECLARE_NONSTDC_NAMES", "0")
            .define("NO_OLDNAMES", None);
    }
    compiler.compile("wcslib_rust_shim");
}
