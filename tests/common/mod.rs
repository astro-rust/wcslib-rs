//! Helpers shared by the integration tests.
#![allow(dead_code, reason = "each test file uses a part of the helpers")]

use std::path::{Path, PathBuf};

use wcslib_rust::Status;

/// Pad each line of `text` to a FITS card.
#[track_caller]
pub fn cards(text: &str) -> Vec<[u8; 80]> {
    let mut cards = Vec::new();
    for (index, line) in text.lines().enumerate() {
        cards.push(card(line.as_bytes(), "text", index + 1));
    }
    cards
}

/// `source` and `line` tell where a record is that is too long.
#[track_caller]
fn card(text: &[u8], source: &str, line: usize) -> [u8; 80] {
    let length = text.len();
    assert!(
        length <= 80,
        "{source}, line {line}: {length} bytes do not fit in a FITS card"
    );
    let mut card = [b' '; 80];
    card[..length].copy_from_slice(text);
    card
}

/// Path of a file in WCSLIB's own test directory, which wcslib-src carries.
pub fn wcslib_test_file(name: &str) -> PathBuf {
    Path::new(env!("WCSLIB_TEST_DIR")).join(name)
}

fn read(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

/// Read a text file in WCSLIB's test directory, with `\n` as line end.
///
/// Git can check the files out with `\r\n` on Windows.
pub fn wcslib_test_text(name: &str) -> String {
    String::from_utf8_lossy(&read(&wcslib_test_file(name))).replace("\r\n", "\n")
}

/// Read the FITS cards of a WCSLIB `*.keyrec` test file.
///
/// The files hold one card per line without trailing blanks, after a
/// preamble of comment lines that start with `#`. The lines can end with
/// `\r\n`, see [`wcslib_test_text`].
pub fn keyrec_cards(name: &str) -> Vec<[u8; 80]> {
    let bytes = read(&wcslib_test_file(name));
    bytes
        .strip_suffix(b"\n")
        .unwrap_or(&bytes)
        .split(|&byte| byte == b'\n')
        .map(|line| line.strip_suffix(b"\r").unwrap_or(line))
        .enumerate()
        .filter(|(_, line)| !line.starts_with(b"#"))
        .map(|(index, line)| card(line, name, index + 1))
        .collect()
}

/// The status of each row as a bit mask.
pub fn bits(status: &[Status]) -> Vec<u32> {
    status.iter().map(|status| status.bits()).collect()
}

/// 1 for an invalid row and 0 for a valid one.
pub fn invalid(status: &[Status]) -> Vec<u32> {
    status
        .iter()
        .map(|status| u32::from(!status.is_valid()))
        .collect()
}
