//! Opt-in comparison of distorted images with Astropy:
//!
//! ```sh
//! uv run --locked cargo test --locked --test astropy_front_door -- --ignored
//! ```
//!
//! Astropy has its own code for SIP, so this checks the polynomials too.
#![cfg(not(target_family = "wasm"))]

use std::env;
use std::process::Command;

use wcslib_rust::{CelestialWcs, PixelOrigin};

const SKY_TOLERANCE_DEG: f64 = 1e-8;
const PIXEL_TOLERANCE: f64 = 1e-6;

#[test]
#[ignore = "requires local Astropy WCS test data"]
fn distorted_images_agree_with_astropy() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/front_door.py");
    let output = Command::new(python).arg(script).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = String::from_utf8(output.stdout).unwrap();
    let (versions, cases) = output.split_once('\n').unwrap();
    println!("{versions}");

    let mut compared = 0;
    for case in cases.split_terminator("\n\n") {
        let mut lines = case.lines();
        let name = lines.next().unwrap();
        let (pairs, _) = lines.next().unwrap().as_bytes().as_chunks::<2>();
        let header: Vec<u8> = pairs
            .iter()
            .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect();
        let wcs = CelestialWcs::from_header_bytes(&header).unwrap();
        let (mut pixels, mut sky) = (Vec::new(), Vec::new());
        for line in lines {
            let values: Vec<f64> = line.split(' ').map(|text| text.parse().unwrap()).collect();
            pixels.push([values[0], values[1]]);
            sky.push([values[2], values[3]]);
        }
        let origin = PixelOrigin::FitsOneBased;
        for (row, [lon, lat]) in wcs
            .pixel_to_world(&pixels, origin)
            .unwrap()
            .rows()
            .zip(&sky)
        {
            let [a, b] = row.unwrap();
            let offset = ((a - lon) * lat.to_radians().cos()).hypot(b - lat);
            assert!(offset <= SKY_TOLERANCE_DEG, "{name}: {offset} deg");
        }
        for (row, [x, y]) in wcs
            .world_to_pixel(&sky, origin)
            .unwrap()
            .rows()
            .zip(&pixels)
        {
            let [a, b] = row.unwrap();
            let offset = (a - x).hypot(b - y);
            assert!(offset <= PIXEL_TOLERANCE, "{name}: {offset} pixels");
        }
        compared += pixels.len();
    }
    assert_eq!(compared, 3 * 49);
}
