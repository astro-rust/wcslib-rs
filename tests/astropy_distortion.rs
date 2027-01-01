//! Opt-in comparison of SIP with Astropy, which has its own code for it.
//!
//! ```text
//! uv run --locked cargo test --locked --test astropy_distortion -- --ignored --nocapture
//! ```
#![cfg(all(wcslib_fixes, not(target_family = "wasm")))]

use std::{env, process::Command};

use wcslib_rust::distortion::DistortionKind;
use wcslib_rust::{PixelOrigin, Wcs};

/// Written down before the first run.
const SKY_TOLERANCE_DEG: f64 = 1e-9;
const PIXEL_TOLERANCE: f64 = 1e-6;

#[test]
#[ignore = "requires local Astropy WCS test data"]
fn sip_matches_astropy() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| {
        if cfg!(windows) || env::var_os("VIRTUAL_ENV").is_some() {
            "python".into()
        } else {
            "python3".into()
        }
    });
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/distortion.py");
    let output = Command::new(python)
        .arg(script)
        .output()
        .expect("run distortion.py with local Astropy");
    assert!(
        output.status.success(),
        "Astropy reference failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("reference emits UTF-8");
    let mut lines = stdout.lines();
    println!("{}", lines.next().expect("Astropy version"));

    let mut cases = 0;
    let mut failures = Vec::new();
    while let Some(line) = lines.next() {
        let [name, rows, hex] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("invalid case: {line}");
        };
        let header: Vec<u8> = hex
            .as_bytes()
            .chunks(2)
            .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let wcs = Wcs::from_header_bytes(&header).unwrap_or_else(|e| panic!("{name}: {e}"));
        let sip = wcs.prior_distortion().expect("SIP");
        assert_eq!(sip.axes[0].as_ref().unwrap().kind, DistortionKind::Sip);

        let values: Vec<Vec<f64>> = lines
            .by_ref()
            .take(rows.parse().unwrap())
            .map(|line| line.split(' ').map(|v| v.parse().unwrap()).collect())
            .collect();
        let column = |first: usize| -> Vec<f64> {
            values
                .iter()
                .flat_map(|row| row[first..first + 2].to_vec())
                .collect()
        };
        let [pixels, world, back] = [0, 2, 4].map(column);
        let ours = wcs
            .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
            .unwrap();
        // The same sky position for both, to compare the inverses alone.
        let inverse = wcs
            .world_to_pixel(&world, PixelOrigin::FitsOneBased)
            .unwrap();
        assert!(
            ours.status.iter().chain(&inverse.status).all(|&s| s == 0),
            "{name}"
        );
        let largest = |a: &[f64], b: &[f64]| {
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
        };
        let sky = largest(&ours.coords, &world);
        let pixel = largest(&inverse.coords, &back);
        println!("{name}: {rows} pixels, sky {sky:.1e} deg, pixel {pixel:.1e}");
        if sky > SKY_TOLERANCE_DEG || pixel > PIXEL_TOLERANCE {
            failures.push(name);
        }
        cases += 1;
    }
    assert_eq!(cases, 5);
    assert!(failures.is_empty(), "above the tolerance: {failures:?}");
}
