//! Helpers shared by the integration tests.
#![allow(dead_code, reason = "each test file uses a part of the helpers")]

use std::path::PathBuf;

/// Pad each line of `text` to a FITS card.
pub fn cards(text: &str) -> Vec<[u8; 80]> {
    text.lines().map(|line| card(line.as_bytes())).collect()
}

fn card(text: &[u8]) -> [u8; 80] {
    let mut card = [b' '; 80];
    card[..text.len()].copy_from_slice(text);
    card
}

/// Path of a file in WCSLIB's own test directory, in the source submodule.
pub fn wcslib_test_file(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("wcslib-src/wcslib/C/test")
        .join(name)
}

/// Read the FITS cards of a WCSLIB `*.keyrec` test file.
///
/// The files hold one card per line without trailing blanks, after a
/// preamble of comment lines that start with `#`.
pub fn keyrec_cards(name: &str) -> Vec<[u8; 80]> {
    let path = wcslib_test_file(name);
    let bytes = std::fs::read(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    bytes
        .strip_suffix(b"\n")
        .unwrap_or(&bytes)
        .split(|&byte| byte == b'\n')
        .filter(|line| !line.starts_with(b"#"))
        .map(card)
        .collect()
}
