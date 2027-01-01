//! Units: WCSLIB's `tunits.c` through the safe API, and analytic cases.

mod common;

use std::f64::consts::{LN_10, PI};
use std::fs;

use wcslib_rust::units::{self, AmbiguousUnits, Dimension, UnitFunction};
use wcslib_rust::{Error, ErrorKind};

/// Relative tolerance for analytic values.
const TOLERANCE: f64 = 1e-14;
/// `tunits.out` holds 8 significant digits.
const PRINTED: f64 = 5e-8;

#[track_caller]
fn near(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= TOLERANCE * expected.abs(),
        "{actual} != {expected}"
    );
}

/// Port of `tunits.c`: run its input file and compare the report, word by
/// word, with the numbers and texts in the expected output file.
#[test]
fn report_matches_tunits_out() {
    let input = fs::read_to_string(common::wcslib_test_file("units_test")).unwrap();
    let expected = fs::read_to_string(common::wcslib_test_file("tunits.out")).unwrap();

    let mut report = String::new();
    let mut lines = input.lines();
    while let Some(have) = lines.next() {
        report += &format!("Unit string (have): {have}\n");
        let have = translated(have, &mut report);
        let Some(want) = lines.next() else { break };
        if want.is_empty() {
            let unit = units::parse(&have).unwrap();
            report += &format!("Parsing: \"{have}\"\n{:e} *\n", unit.scale);
            for (dimension, exponent) in unit.dimensions() {
                report += &format!("{exponent} {dimension}");
                if let Some(unit) = dimension.unit() {
                    report += &format!(" ({unit})");
                }
                report += "\n";
            }
        } else {
            report += &format!("Unit string (want): {want}\n");
            let want = translated(want, &mut report);
            let conversion = units::conversion(&have, &want).unwrap();
            assert_eq!(conversion.power, 1.0);
            report += &format!("Conversion: \"{have}\" -> \"{want}\"\n");
            report += &format!("= {:e} * value", conversion.scale);
            if conversion.offset != 0.0 {
                report += &format!(" + {}", conversion.offset);
            }
            report += "\n";
        }
    }

    let expected: Vec<_> = expected.lines().skip(2).collect();
    let expected = expected.join("\n");
    let expected: Vec<_> = expected.split_whitespace().collect();
    let actual: Vec<_> = report.split_whitespace().collect();
    assert_eq!(actual.len(), expected.len(), "{report}");
    for (actual, expected) in actual.iter().zip(expected) {
        match (actual.parse::<f64>(), expected.parse::<f64>()) {
            (Ok(actual), Ok(expected)) => assert!(
                (actual - expected).abs() <= PRINTED * expected.abs(),
                "{actual} != {expected}"
            ),
            _ => assert_eq!(*actual, expected, "{report}"),
        }
    }
}

fn translated(unit: &str, report: &mut String) -> String {
    let translation = units::translate(unit, AmbiguousUnits::AS_TIME).unwrap();
    if translation.changed {
        *report += &format!("Translation: {}", translation.unit);
        if translation.ambiguous {
            *report += " (WARNING: Potentially unsafe translation)";
        }
        *report += "\n";
    }
    translation.unit
}

#[test]
fn linear_conversions() {
    for (have, want, scale) in [
        ("deg", "rad", PI / 180.0),
        ("arcsec", "deg", 1.0 / 3600.0),
        ("km/s", "m/s", 1e3),
        ("Angstrom", "m", 1e-10),
        ("Jy", "W/m^2/Hz", 1e-26),
        ("mJy/beam", "Jy/beam", 1e-3),
        ("10**(-7) J", "erg", 1.0),
        ("[km/s] Radial velocity", "m s-1", 1e3),
    ] {
        let conversion = units::conversion(have, want).unwrap();
        near(conversion.scale, scale);
        assert_eq!((conversion.offset, conversion.power), (0.0, 1.0));
    }

    let conversion = units::conversion("h", "s").unwrap();
    let mut values = [0.5, -2.0];
    assert_eq!(conversion.apply_slice(&values), [1800.0, -7200.0]);
    conversion.apply_in_place(&mut values);
    assert_eq!(values, [1800.0, -7200.0]);
}

/// 2.5 MHz, written in every function that the units allow.
#[test]
fn conversions_between_functions() {
    let [mhz, hz] = [2.5_f64, 2.5e6];
    for (have, want, value, expected) in [
        ("log(MHz)", "log(Hz)", mhz.log10(), hz.log10()),
        ("log(MHz)", "ln(Hz)", mhz.log10(), hz.ln()),
        ("ln(MHz)", "ln(Hz)", mhz.ln(), hz.ln()),
        ("ln(MHz)", "log(Hz)", mhz.ln(), hz.log10()),
        ("ln(Hz)", "log(Hz)", hz.ln(), hz.ln() / LN_10),
        ("exp(ms)", "exp(/Hz)", 3.0_f64.exp(), 0.003_f64.exp()),
    ] {
        let conversion = units::conversion(have, want).unwrap();
        near(conversion.apply(value), expected);
    }
}

#[test]
fn parsed_units() {
    let unit = units::parse("log(erg/s/cm**2)").unwrap();
    assert_eq!(unit.function, Some(UnitFunction::Log10));
    near(unit.scale, 1e-3);
    assert_eq!(
        unit.dimensions().collect::<Vec<_>>(),
        [(Dimension::Mass, 1.0), (Dimension::Time, -3.0)]
    );

    // One unit for each remaining dimension.
    for (text, dimension) in [
        ("sr", Dimension::SolidAngle),
        ("C", Dimension::Charge),
        ("mol", Dimension::Mole),
        ("K", Dimension::Temperature),
        ("cd", Dimension::LuminousIntensity),
        ("beam", Dimension::Beam),
        ("chan", Dimension::Bin),
        ("bit", Dimension::Bit),
        ("ph", Dimension::Count),
        ("mag", Dimension::Magnitude),
        ("pix", Dimension::Pixel),
        ("Sun", Dimension::SolarRatio),
        ("voxel", Dimension::Voxel),
    ] {
        let unit = units::parse(text).unwrap();
        assert_eq!(unit.dimensions().collect::<Vec<_>>(), [(dimension, 1.0)]);
    }

    for (text, function, name) in [
        ("log(Hz)", UnitFunction::Log10, "log"),
        ("ln(Hz)", UnitFunction::Ln, "ln"),
        ("exp(Hz)", UnitFunction::Exp, "exp"),
    ] {
        assert_eq!(units::parse(text).unwrap().function, Some(function));
        assert_eq!(function.to_string(), name);
    }
    assert_eq!(units::parse("log(m)^2"), units::parse("log(m2)"));

    let unit = units::parse("m^(0.333333333333)").unwrap();
    assert_eq!(unit.exponent(Dimension::Length), 0.333333333333);
    assert!(units::parse("").unwrap().is_dimensionless());
}

#[test]
fn translation_of_ambiguous_letters() {
    let [seconds, hours, days] = [0, 1, 2].map(|letter| AmbiguousUnits {
        seconds: letter == 0,
        hours: letter == 1,
        days: letter == 2,
    });
    for (text, options, unit, changed, ambiguous) in [
        ("S", AmbiguousUnits::KEEP, "S", false, true),
        (" M / S", AmbiguousUnits::KEEP, "m/S", true, true),
        ("S H D", seconds, "s H D", true, true),
        ("S H D", hours, "S h D", true, true),
        ("S H D", days, "S H d", true, true),
        ("S H D", AmbiguousUnits::AS_TIME, "s h d", true, true),
        (" km / s ", AmbiguousUnits::AS_TIME, "km/s", false, false),
        (
            "furlongs",
            AmbiguousUnits::AS_TIME,
            "furlongs",
            false,
            false,
        ),
        (
            " [DEGREES] Pointing in DEGREES",
            AmbiguousUnits::KEEP,
            "[deg] Pointing in DEGREES",
            true,
            false,
        ),
    ] {
        let translation = units::translate(text, options).unwrap();
        assert_eq!(translation.unit, unit);
        assert_eq!(
            (translation.changed, translation.ambiguous),
            (changed, ambiguous)
        );
    }
}

#[test]
fn invalid_units() {
    for (have, want, status, message) in [
        (
            "km",
            "s",
            10,
            "Mismatched units type 'length': have 'km', want 's'",
        ),
        (
            "log(Hz)",
            "Hz",
            11,
            "Mismatched unit functions: have 'log(Hz)' (log), want 'Hz' (none)",
        ),
        ("m/", "m", 2, "Dangling binary operator in 'm/'"),
        (
            "furlong",
            "m",
            3,
            "Invalid symbol in INITIAL context in 'furlong'",
        ),
        ("(m", "m", 7, "Unbalanced parenthesis in '(m'"),
    ] {
        let Err(Error::Library(error)) = units::conversion(have, want) else {
            panic!("{have} -> {want}");
        };
        assert_eq!(error.function, "wcsunitse");
        assert_eq!(error.kind, ErrorKind::InvalidUnit);
        assert_eq!((error.status, error.message.as_str()), (status, message));
    }
    // An exponent beyond the range of a C int.
    let large = units::parse("m^4294967297");
    #[cfg(not(wcslib_fixes))]
    assert!(matches!(large, Err(Error::InvalidArgument(_))));
    #[cfg(wcslib_fixes)]
    assert_eq!(large.unwrap().exponent(Dimension::Length), 4294967297.0);
    for unit in ["µm", "m\n", &"m ".repeat(36)] {
        assert!(matches!(units::parse(unit), Err(Error::InvalidArgument(_))));
    }
}

/// A blank that means multiplication survives the translation.
#[cfg(wcslib_fixes)]
#[test]
fn translated_products_parse() {
    for (text, product) in [
        ("10 SEC", "10.s"),
        ("(KM)  SEC", "km.s"),
        ("JY M2 HZ", "Jy.m2.Hz"),
        ("m^(-2) SEC", "s/m2"),
    ] {
        let unit = units::translate(text, AmbiguousUnits::KEEP).unwrap().unit;
        assert_eq!(units::parse(&unit), units::parse(product), "{unit}");
        assert!(units::parse(&unit).is_ok());
    }
}

/// Definitions of the derived units in the FITS standard 4.0, tables 3 and 4.
#[cfg(wcslib_fixes)]
#[test]
fn electromagnetic_units() {
    for (unit, definition, scale) in [
        ("V", "J/C", 1.0),
        ("F", "C/V", 1.0),
        ("Wb", "V.s", 1.0),
        ("T", "kg/s^2/A", 1.0),
        ("G", "T", 1e-4),
        ("H", "Wb/A", 1.0),
        ("Ohm", "V/A", 1.0),
    ] {
        near(units::conversion(unit, definition).unwrap().scale, scale);
    }
}
