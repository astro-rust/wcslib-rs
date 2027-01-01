//! Opt-in comparison of `-TAB` coordinates with Astropy.
//!
//! Both call WCSLIB, so this checks how the wrapper passes on the tables and
//! coordinates, not the interpolation. Run with
//! `uv run --locked cargo test --locked --test astropy_tabular -- --ignored`.
#![cfg(not(target_family = "wasm"))]

use std::process::Command;
use std::str::Lines;

use wcslib_rust::tabular::TableData;
use wcslib_rust::{Error, PixelOrigin, Status, WcsParams};

/// Relative to the larger of 1 and the value.
const TOLERANCE: f64 = 1e-9;

fn numbers(line: &str) -> Vec<f64> {
    line.split_whitespace()
        .map(|word| word.parse().unwrap())
        .collect()
}

fn rows(lines: &mut Lines<'_>, count: usize) -> Vec<f64> {
    lines.take(count).flat_map(numbers).collect()
}

fn assert_matches(name: &str, status: &[Status], actual: &[f64], expected: &[f64]) {
    assert_eq!(actual.len(), expected.len());
    let naxis = actual.len() / status.len();
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        // Astropy keeps the valid elements of a row, this crate none.
        if status[index / naxis].bits() & (1 << (index % naxis)) != 0 {
            assert!(actual.is_nan() && expected.is_nan(), "{name}: {index}");
        } else if status[index / naxis].is_valid() {
            let limit = TOLERANCE * expected.abs().max(1.0);
            assert!(
                (actual - expected).abs() <= limit,
                "{name}: {index}: {actual} instead of {expected}"
            );
        }
    }
}

#[test]
#[ignore = "requires Astropy and its WCS test data"]
fn matches_astropy_tables() {
    let python = std::env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let output = Command::new(python)
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/astropy/tabular.py"
        ))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    let mut lines = text.lines();
    println!("{}", lines.next().unwrap());

    let mut cases = 0;
    while let Some(line) = lines.next() {
        let [_, name, naxis] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("{line}");
        };
        let hex = lines.next().unwrap().strip_prefix("header ").unwrap();
        let bytes: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|start| u8::from_str_radix(&hex[start..start + 2], 16).unwrap())
            .collect();
        let mut arrays = Vec::new();
        let count = loop {
            let line = lines.next().unwrap();
            match line.split(' ').collect::<Vec<_>>()[..] {
                ["array", extname, extver, column, shape] => arrays.push((
                    (extname, extver.parse().unwrap(), column),
                    TableData::new(
                        numbers(lines.next().unwrap()),
                        shape
                            .split(',')
                            .map(|n| n.parse().unwrap())
                            .collect::<Vec<usize>>(),
                    ),
                )),
                ["rows", count] => break count.parse().unwrap(),
                _ => panic!("{line}"),
            }
        };
        let params = WcsParams::from_header_bytes(&bytes).unwrap();
        let wcs = params
            .into_wcs_with_tables(|request| {
                let key = (
                    request.extname.as_str(),
                    request.extver,
                    request.column.as_str(),
                );
                let (_, data) = arrays.iter().find(|(name, _)| *name == key).unwrap();
                Ok::<_, Error>(data.clone())
            })
            .unwrap();
        assert_eq!(wcs.naxis().to_string(), naxis);

        let pixel = rows(&mut lines, count);
        let expected = rows(&mut lines, count);
        let world = wcs.pixel_to_world(&pixel, PixelOrigin::OneBased).unwrap();
        assert_matches(name, world.status(), world.values(), &expected);
        let back = wcs
            .world_to_pixel(&expected, PixelOrigin::OneBased)
            .unwrap();
        assert_matches(name, back.status(), back.values(), &rows(&mut lines, count));
        let valid = |status: &[Status]| status.iter().filter(|status| status.is_valid()).count();
        println!(
            "{name}: {} world and {} pixel rows valid of {count}",
            valid(world.status()),
            valid(back.status())
        );
        cases += 1;
    }
    assert_eq!(cases, 3);
}
