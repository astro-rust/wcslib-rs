//! Opt-in comparison of `wcslib_rust` whole-WCS operations with Astropy. See
//! `tests/astropy/README.md` for the environment. Both call WCSLIB, so this
//! checks the two wrappers against each other.
#![cfg(not(target_family = "wasm"))]

mod common;

use std::{env, process::Command};

use common::cards;
use wcslib_rust::axis::AxisKind;
use wcslib_rust::compare::{CompareOptions, CrpixComparison};
use wcslib_rust::mixed::{KnownCelestial, KnownPixel, MixedSearch};
use wcslib_rust::projection::BoundsChecks;
use wcslib_rust::spectral::SpectralVariable;
use wcslib_rust::{AxisSelector, Error, PixelOrigin, Wcs};

const FITS: PixelOrigin = PixelOrigin::OneBased;
const RELATIVE_TOLERANCE: f64 = 1e-12;
/// Of `wcsmix`, which stops within 1e-10 of the given pixel coordinate.
const MIX_TOLERANCE: f64 = 1e-9;

fn assert_near(actual: &[f64], expected: &[f64], relative: f64, context: &str) {
    assert_eq!(actual.len(), expected.len(), "{context}");
    for (a, e) in actual.iter().zip(expected) {
        let near = (a - e).abs() <= relative * e.abs().max(1.0) || (a.is_nan() && e.is_nan());
        assert!(near, "{context}: expected {e}, got {a}");
    }
}

fn from_hex(text: &str) -> Wcs {
    let (pairs, _) = text.as_bytes().as_chunks::<2>();
    let bytes = pairs
        .iter()
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect();
    Wcs::from_header_cards(&cards(&String::from_utf8(bytes).unwrap())).unwrap()
}

fn selector(name: &str) -> AxisSelector<'static> {
    match name {
        "celestial" => AxisSelector::Celestial,
        "longitude" => AxisSelector::Longitude,
        "latitude" => AxisSelector::Latitude,
        "spectral" => AxisSelector::Spectral,
        "stokes" => AxisSelector::Stokes,
        "time" => AxisSelector::Time,
        "new" => AxisSelector::New,
        "except-spectral" => AxisSelector::Except(&[AxisKind::Spectral]),
        index => AxisSelector::Axis(index.parse().unwrap()),
    }
}

/// All combinations of options and tolerances, in the order of operations.py.
fn compare(a: &Wcs, b: &Wcs) -> Vec<f64> {
    let mut equal = Vec::new();
    for ignore_ancillary in [false, true] {
        for crpix in [
            CrpixComparison::Match,
            CrpixComparison::Tiling,
            CrpixComparison::Ignore,
        ] {
            for tolerance in [0.0, 1.5e-5, 3e-5, 1.0] {
                let mut options = CompareOptions::new().crpix(crpix);
                if ignore_ancillary {
                    options = options.ignore_ancillary();
                }
                equal.push(f64::from(a.compare(b, options, tolerance).unwrap()));
            }
        }
    }
    equal
}

fn mix(wcs: &Wcs, arguments: &[&str]) -> Option<Vec<f64>> {
    let number = |index: usize| arguments[index].parse::<f64>().unwrap();
    let known = match arguments[2] {
        "1" => KnownCelestial::Longitude,
        _ => KnownCelestial::Latitude,
    };
    let result = wcs.solve_mixed(
        KnownPixel {
            axis: arguments[0].parse().unwrap(),
            value: number(1),
        },
        known,
        &[84.0, 1.42e9, 21.0, 1.0],
        MixedSearch::new([number(3), number(4)]).step(1.0),
        PixelOrigin::ZeroBased,
    );
    match result {
        Ok(solution) => Some([solution.world, solution.pixel].concat()),
        Err(Error::Library(_)) => Some(Vec::new()),
        Err(error) => panic!("{error}"),
    }
}

#[test]
#[ignore = "requires Astropy"]
fn operations_match_astropy() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/operations.py");
    let output = Command::new(python).arg(script).output().unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    let stdout = String::from_utf8(output.stdout).unwrap();
    let mut lines = stdout.lines();
    println!("{}", lines.next().unwrap());

    let mut current = None;
    let mut compared = 0;
    while let Some(operation) = lines.next() {
        let words: Vec<&str> = operation.split(' ').collect();
        if words[0] == "header" {
            current = Some(from_hex(words[1]));
            continue;
        }
        let wcs = current.as_mut().unwrap();
        let texts: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
        let expected: Vec<f64> = lines
            .next()
            .unwrap()
            .split_whitespace()
            .map(|number| number.parse().unwrap())
            .collect();
        match words[0] {
            "sub" => {
                let selectors: Vec<_> = words[1].split(',').map(selector).collect();
                let (sub, origin) = wcs.select_axes(&selectors).unwrap();
                assert_eq!(origin.len(), texts.len(), "{operation}");
                for ((axis, ctype), text) in origin.iter().zip(sub.ctype()).zip(&texts) {
                    assert_eq!(ctype, text.trim_start_matches('-'), "{operation}");
                    assert_eq!(ctype, axis.map_or("", |axis| wcs.ctype()[axis]));
                }
                let (pixels, world) = expected.split_at(expected.len() / 2);
                let actual = sub.pixel_to_world(pixels, FITS).unwrap();
                assert_near(actual.values(), world, RELATIVE_TOLERANCE, operation);
                if words[1] == "celestial" {
                    let sky = wcs.celestial().unwrap();
                    let (pixels, _) = pixels.as_chunks::<2>();
                    for (row, world) in sky
                        .pixel_to_world(pixels, FITS)
                        .unwrap()
                        .rows()
                        .zip(world.chunks(2))
                    {
                        assert_near(&row.unwrap(), world, RELATIVE_TOLERANCE, operation);
                    }
                }
            }
            "compare" => assert_eq!(compare(wcs, &from_hex(words[1])), expected),
            "mix" => match mix(wcs, &words[1..]) {
                Some(actual) => assert_near(&actual, &expected, MIX_TOLERANCE, operation),
                None => continue,
            },
            "sptr" => {
                let variable = SpectralVariable::from_code(&words[1][..4]).unwrap();
                wcs.translate_spectral(variable).unwrap();
                assert_eq!(wcs.ctype()[1], texts[0]);
                assert_eq!(
                    wcs.cunit()[1],
                    texts.get(1).map_or("", |text| text.trim_matches('-'))
                );
                let pixels: Vec<f64> = (0..10)
                    .flat_map(|i| [1.0, f64::from(1 + 20 * i), 3.0, 1.0])
                    .collect();
                let actual = wcs.pixel_to_world(&pixels, FITS).unwrap();
                assert_near(actual.values(), &expected, RELATIVE_TOLERANCE, operation);
            }
            "bounds" => {
                wcs.set_bounds_checks(match words[1] {
                    "1" => BoundsChecks::ALL,
                    _ => BoundsChecks::NONE,
                });
                let sky = [10.0, 80.0, 10.0, 0.0, 10.0, -50.0];
                let actual = wcs.world_to_pixel(&sky, FITS).unwrap();
                assert_near(actual.values(), &expected, RELATIVE_TOLERANCE, operation);
            }
            other => panic!("unknown operation {other}"),
        }
        compared += 1;
    }
    println!("{compared} results agree");
    assert!(compared >= 20);
}
