//! Opt-in comparison of SIP with Astropy, which has its own code for it.
//!
//! ```text
//! uv run --locked cargo test --locked --test astropy_distortion -- --ignored --nocapture
//! ```
#![cfg(not(target_family = "wasm"))]

use std::{env, process::Command};

use wcslib::distortion::DistortionKind;
use wcslib::{PixelOrigin, Wcs};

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

        let rows: usize = rows.parse().unwrap();
        assert_eq!(rows, 9 * 9, "{name}: expected a 9 by 9 grid");
        let values: Vec<Vec<f64>> = lines
            .by_ref()
            .take(rows)
            .map(|line| line.split(' ').map(|v| v.parse().unwrap()).collect())
            .collect();
        assert_eq!(values.len(), rows, "{name}: missing reference rows");
        for row in &values {
            assert_eq!(row.len(), 6, "{name}: expected three pairs");
            assert!(row.iter().all(|v| v.is_finite()), "{name}: {row:?}");
        }
        let column = |first: usize| -> Vec<f64> {
            values
                .iter()
                .flat_map(|row| row[first..first + 2].to_vec())
                .collect()
        };
        let [pixels, world, back] = [0, 2, 4].map(column);
        let ours = wcs.pixel_to_world(&pixels, PixelOrigin::OneBased).unwrap();
        // The same sky position for both, to compare the inverses alone.
        let inverse = wcs.world_to_pixel(&world, PixelOrigin::OneBased).unwrap();
        assert!(ours.all_valid() && inverse.all_valid(), "{name}");
        let largest = |a: &[f64], b: &[f64]| {
            assert_eq!(a.len(), b.len(), "{name}");
            assert!(a.iter().all(|v| v.is_finite()), "{name}: nonfinite result");
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
        };
        let sky = largest(ours.values(), &world);
        let pixel = largest(inverse.values(), &back);
        println!("{name}: {rows} pixels, sky {sky:.1e} deg, pixel {pixel:.1e}");
        if sky > SKY_TOLERANCE_DEG || pixel > PIXEL_TOLERANCE {
            failures.push(name);
        }
        cases += 1;
    }
    assert_eq!(cases, 5);
    assert!(failures.is_empty(), "above the tolerance: {failures:?}");
}
