fn main() {
    println!("cargo::rerun-if-changed=src/adapter.c");
    println!("cargo::rerun-if-env-changed=DOCS_RS");
    // Rustdoc can render the API without linking its C implementation.
    if std::env::var("DOCS_RS").is_ok_and(|value| value == "1") {
        return;
    }

    let static_wcslib = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "emscripten");
    let configure = || {
        let mut config = pkg_config::Config::new();
        config.atleast_version("8.10").statik(static_wcslib);
        config
    };
    let library = configure()
        .cargo_metadata(false)
        .probe("wcslib")
        .expect("WCSLIB 8.10 or later is required. Set PKG_CONFIG_PATH for custom installs.");
    cc::Build::new()
        .includes(library.include_paths)
        .file("src/adapter.c")
        .std("c11")
        .compile("wcslib_rust_adapter");
    // Emit WCSLIB's linker flags after the static adapter that references it.
    configure()
        .probe("wcslib")
        .expect("WCSLIB could not be linked");
}
