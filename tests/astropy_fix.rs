//! `WcsParams::fix` against Astropy's `Wcsprm.fix()`.
//!
//! Both call WCSLIB, so this checks the wrapper: the report, the messages
//! and the values that a fix leaves behind. Run it as `tests/astropy/README.md`
//! describes, with `--test astropy_fix`.
#![cfg(not(target_family = "wasm"))]

use std::{env, process::Command};

use wcslib_rust::fix::{FixOptions, FixOutcome, Fixer};
use wcslib_rust::units::AmbiguousUnits;
use wcslib_rust::{Error, WcsParams};

fn text(hex: &str) -> String {
    if hex == "-" {
        return String::new();
    }
    String::from_utf8(bytes(hex)).unwrap()
}

fn bytes(hex: &str) -> Vec<u8> {
    hex.as_bytes()
        .chunks(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

/// The text that Astropy puts into its dictionary.
fn astropy_text(outcome: &FixOutcome) -> &str {
    match outcome {
        FixOutcome::Changed { message } => message,
        FixOutcome::Failed {
            error: Error::Library(error),
        } => &error.message,
        FixOutcome::Failed { error } => panic!("{error}"),
        FixOutcome::NoChange | FixOutcome::Skipped => "No change",
    }
}

#[test]
#[ignore = "requires local Astropy WCS test data"]
fn matches_astropy_fix() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let output = Command::new(python)
        .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/fix.py"))
        .output()
        .expect("run fix.py with local Astropy");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let (version, cases) = stdout.split_once("\ncase ").expect("cases");
    println!("{version}");

    let (mut compared, mut changed, mut failed) = (0, 0, 0);
    for case in cases.split("\ncase ") {
        let mut lines = case.lines();
        let (name, header) = lines.next().unwrap().split_once(' ').unwrap();
        // Stricter than Astropy: every card must be valid.
        let mut params = match WcsParams::from_header_bytes(&bytes(header)) {
            Ok(params) => params,
            Err(error) => {
                println!("{name}: skipped, {error}");
                continue;
            }
        };
        let fields = |line: Option<&str>, key: &str| -> Vec<String> {
            let mut fields = line.unwrap().split(' ').map(str::to_owned);
            assert_eq!(fields.next().unwrap(), key, "{name}");
            fields.collect()
        };
        let size = fields(lines.next(), "size");
        let report = params
            .fix(
                &FixOptions::new()
                    .ambiguous_units(AmbiguousUnits::AS_TIME)
                    .image_size(
                        size.iter()
                            .map(|size| size.parse().unwrap())
                            .collect::<Vec<usize>>(),
                    ),
            )
            .unwrap();
        for &fixer in Fixer::ALL {
            let expected = text(&fields(lines.next(), fixer.name())[0]);
            // The message of unitfix has no closing quote in WCSLIB 8.10.
            let complete = |message: &str| message.trim_end_matches('\'').to_owned();
            let actual = complete(astropy_text(&report[fixer]));
            assert_eq!(actual, complete(&expected), "{name} {fixer}");
            changed += usize::from(report[fixer].is_changed());
            failed += usize::from(report[fixer].error().is_some());
        }
        compared += 1;

        let line = lines.next();
        let wcs = match params.into_wcs() {
            Ok(wcs) => wcs,
            Err(error) => {
                assert_eq!(line, Some("unset"), "{name}: {error}");
                continue;
            }
        };
        let texts = |line, key| {
            fields(line, key)
                .iter()
                .map(|hex| text(hex))
                .collect::<Vec<_>>()
        };
        assert_eq!(wcs.ctype(), texts(line, "ctype"), "{name}");
        assert_eq!(wcs.cunit(), texts(lines.next(), "cunit"), "{name}");
        let values: Vec<f64> = fields(lines.next(), "values")
            .iter()
            .map(|value| value.parse().unwrap())
            .collect();
        assert_eq!(
            [wcs.crpix(), wcs.crval(), wcs.cdelt()].concat(),
            values,
            "{name}"
        );
    }
    println!("{compared} headers, {changed} repairs, {failed} failures");
    assert!(compared >= 50 && changed >= 15 && failed >= 5);
}
