fn main() {
    println!("cargo::rerun-if-changed=src/adapter.c");
    println!("cargo::rerun-if-env-changed=DOCS_RS");
    // Rustdoc can render the API without linking its C implementation.
    if std::env::var("DOCS_RS").is_ok_and(|value| value == "1") {
        return;
    }

    let includes = std::env::var_os("DEP_WCS_INCLUDE").expect("WCSLIB include paths");
    let mut compiler = cc::Build::new();
    compiler
        .includes(std::env::split_paths(&includes))
        .file("src/adapter.c")
        .std("c11");
    if std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows") {
        // Keep the Windows CRTs' deprecated wide-string wcsset alias out.
        compiler
            .define("_CRT_DECLARE_NONSTDC_NAMES", "0")
            .define("NO_OLDNAMES", None);
    }
    compiler.compile("wcslib_rust_adapter");
}
