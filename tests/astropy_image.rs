//! Opt-in comparison of `wcslib::image` with Astropy. See
//! `tests/astropy/README.md` for the environment.
//!
//! ```sh
//! uv run --locked cargo test --locked --test astropy_image -- --ignored --nocapture
//! ```
#![cfg(not(target_family = "wasm"))]

mod common;

use std::{env, process::Command};

use common::cards;
use wcslib::image::{ImageCorners, PixelSlice};
use wcslib::{CelestialWcs, PixelOrigin, Wcs};

const ORIGIN: PixelOrigin = PixelOrigin::ZeroBased;
/// As in `image.py`.
const SHAPE: [usize; 2] = [100, 120];
const PIXEL: [f64; 3] = [20.0, 70.0, 5.0];
/// Largest difference relative to the value, and for values around 0.
const TOLERANCE: f64 = 1e-10;
/// The same for derivatives: Astropy takes the difference over one pixel, which
/// leaves a term of the third order.
const DERIVATIVE_TOLERANCE: f64 = 1e-6;

fn assert_near(actual: &[f64], expected: &[f64], width: usize, tolerance: f64, context: &str) {
    assert_eq!(actual.len(), expected.len(), "{context}");
    for (row, reference) in actual.chunks(width).zip(expected.chunks(width)) {
        let scale = reference.iter().fold(0.0_f64, |max, x| max.max(x.abs()));
        for (a, e) in row.iter().zip(reference) {
            assert!(
                (a - e).abs() <= tolerance * scale,
                "{context}: {row:?} and {reference:?}"
            );
        }
    }
}

fn read(hex: &str) -> Wcs {
    let (pairs, _) = hex.as_bytes().as_chunks::<2>();
    let bytes = pairs
        .iter()
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    Wcs::from_header_cards(&cards(&String::from_utf8(bytes).unwrap())).unwrap()
}

#[test]
#[ignore = "requires Astropy"]
fn image_quantities_match_astropy() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/image.py");
    let output = Command::new(python).arg(script).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let (versions, cases) = stdout.split_once("\nheader ").unwrap();
    println!("{versions}");

    let cases: Vec<(&str, Wcs, Vec<&str>)> = cases
        .split("\nheader ")
        .map(|case| {
            let mut lines = case.lines();
            let (name, header) = lines.next().unwrap().split_once(' ').unwrap();
            (name, read(header), lines.collect())
        })
        .collect();
    let rotated = CelestialWcs::try_from(cases[1].1.clone()).unwrap();
    let mut compared = 0;
    for (name, wcs, lines) in &cases {
        let naxis = wcs.naxis();
        let pixel = &PIXEL[..naxis];
        let linear = wcs.to_linear().unwrap();
        let sky = || CelestialWcs::try_from(wcs.clone()).unwrap();
        let corners = |corners| {
            let points = sky().footprint(SHAPE, corners).unwrap();
            points.values().as_flattened().to_vec()
        };
        let number = |value: bool| f64::from(u8::from(value));
        let mut slices = Vec::new();
        for line in lines {
            let (quantity, numbers) = line.split_once(' ').unwrap();
            let expected: Vec<f64> = numbers.split(' ').map(|x| x.parse().unwrap()).collect();
            let mut tolerance = TOLERANCE;
            let actual = match quantity {
                "matrix" => linear.pixel_scale_matrix(),
                "scales" => linear.pixel_scales(),
                "correlation" => wcs.axis_correlation().into_iter().map(number).collect(),
                "derivatives" => {
                    tolerance = DERIVATIVE_TOLERANCE;
                    wcs.pixel_derivatives(pixel, ORIGIN).unwrap()
                }
                "slice" => {
                    let (starts, steps) = expected.split_at(naxis);
                    let pairs = starts.iter().zip(steps);
                    slices = pairs
                        .map(|(&start, &step)| PixelSlice::new(start).step(step))
                        .collect();
                    continue;
                }
                "sliced" => {
                    let sliced = wcs.slice(&slices).unwrap();
                    let world = sliced.pixel_to_world(pixel, ORIGIN).unwrap();
                    world.into_values()
                }
                "area" => vec![sky().pixel_area()],
                "distorted" => vec![number(!sky().has_square_pixels(1e-5))],
                "centers" => corners(ImageCorners::PixelCenters),
                "edges" => corners(ImageCorners::PixelEdges),
                "there" => {
                    let pixels = [[pixel[0], pixel[1]]];
                    let there = sky().pixel_to_pixel(&rotated, &pixels, ORIGIN).unwrap();
                    there.values()[0].to_vec()
                }
                other => panic!("{other}"),
            };
            // Scale each axis separately. In a cube, the frequency in Hz
            // would otherwise set the tolerance for the sky in degrees.
            let width = match quantity {
                "matrix" | "derivatives" => naxis,
                "scales" | "sliced" => 1,
                _ => expected.len(),
            };
            assert_near(
                &actual,
                &expected,
                width,
                tolerance,
                &format!("{name} {quantity}"),
            );
            compared += 1;
        }
    }
    println!("{compared} quantities of {} headers", cases.len());
    assert!(compared > 50);
}
