//! Opt-in comparison of the lenient constructors with Astropy's `WCS(header)`:
//!
//! ```sh
//! uv run --locked cargo test --locked --test astropy_lenient -- --ignored --nocapture
//! ```
#![cfg(not(target_family = "wasm"))]

use std::{collections::BTreeMap, env, process::Command};

use wcslib_rust::{PixelOrigin, Wcs, header::Repairs};

/// Largest difference relative to the value, and for values around 0.
const TOLERANCE: f64 = 1e-11;

fn from_hex(hex: &str) -> Vec<u8> {
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

#[test]
#[ignore = "requires local Astropy WCS test data"]
fn lenient_read_agrees_with_astropy() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/lenient.py");
    let output = Command::new(python).arg(script).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = String::from_utf8(output.stdout).unwrap();

    let mut repairs: BTreeMap<&str, Repairs> = BTreeMap::new();
    let (mut failures, mut differences) = (Vec::new(), Vec::new());
    let mut compared = 0;
    for case in output.split_terminator("\n\n") {
        let mut lines = case.lines();
        let (name, naxis) = lines.next().unwrap().split_once(' ').unwrap();
        let naxis: usize = naxis.parse().unwrap();
        let header = from_hex(lines.next().unwrap());
        let wcs = match Wcs::from_header_bytes_lenient(&header) {
            Ok((wcs, report)) => {
                repairs.insert(name, report);
                wcs
            }
            Err(error) => {
                println!("{name}: {error}");
                failures.push((name, naxis == 0));
                continue;
            }
        };
        assert_eq!(wcs.naxis(), naxis, "{name}");
        for line in lines {
            let row: Vec<f64> = line
                .split(' ')
                .map(|value| value.parse().unwrap())
                .collect();
            let (pixel, expected) = row.split_at(naxis);
            let world = wcs.pixel_to_world(pixel, PixelOrigin::OneBased).unwrap();
            for (value, expected) in world.values().iter().zip(expected) {
                let equal = (value.is_nan() && expected.is_nan())
                    || (value - expected).abs() <= TOLERANCE * expected.abs().max(1.0);
                if !equal {
                    println!("{name}: {value} instead of {expected}");
                    differences.push(name);
                }
                compared += 1;
            }
        }
    }
    println!("{} headers, {compared} values", repairs.len());
    for (name, repairs) in &repairs {
        if !repairs.is_empty() {
            println!("{name}:\n{repairs}");
        }
    }
    // At a pole of PCO the WCSLIB of Astropy gives no position.
    assert_eq!(differences, ["1904-66_PCO.hdr"; 2]);
    // With the name, whether Astropy fails too. It makes up a linear WCS for
    // the table header, and has its own code for the `PVi_m` cards of SCAMP in
    // the other two.
    assert_eq!(
        failures,
        [
            ("chandra-pixlist-wcs.hdr", false),
            ("invalid_header.hdr", false),
            ("nonstandard_units.hdr", true),
            ("too_many_pv.hdr", false),
        ]
    );

    let accepted = |name: &str| -> Vec<&str> {
        let cards = repairs[name].accepted.iter();
        cards.map(|card| card.card[..8].trim_end()).collect()
    };
    assert_eq!(
        accepted("defunct_keywords.hdr"),
        ["PC001001", "PC001002", "PC002001", "PC002002"]
    );
    assert_eq!(accepted("siponly.hdr"), ["RADECSYS"]);
    assert_eq!(accepted("tpvonly.hdr"), ["RADECSYS"]);
}
