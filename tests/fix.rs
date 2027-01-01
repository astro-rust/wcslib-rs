//! Repair of non-standard values, against `twcsfix.c` of WCSLIB and
//! analytic values.

mod common;

use common::{cards, wcslib_test_text};
use wcslib_rust::fix::{FixOptions, FixOutcome, Fixer, IncompleteTriplet, SplitCdOptions};
use wcslib_rust::units::AmbiguousUnits;
use wcslib_rust::{Error, ErrorKind, PixelOrigin, PvCard, WcsParams};

fn parse(text: &str) -> WcsParams {
    WcsParams::from_fits_cards(&cards(text)).unwrap()
}

fn message(outcome: &FixOutcome) -> &str {
    match outcome {
        FixOutcome::Changed { message } => message,
        FixOutcome::Failed {
            error: Error::Library(error),
        } => &error.message,
        other => panic!("no message: {other:?}"),
    }
}

fn close(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= tolerance, "{actual:?} != {expected:?}");
    }
}

/// The keyvalues of `twcsfix.c`, as a header.
const TWCSFIX: &str = "\
WCSAXES = 3
CRPIX1  = 90.0
CRPIX2  = 90.0
CRPIX3  = 1.0
CDELT1  = -1.0
CDELT2  = 1.0
CDELT3  = 19.68717093222
CUNIT1  = 'ARCSEC  '
CUNIT2  = 'ARCSEC  '
CUNIT3  = 'KM/SEC  '
CTYPE1  = 'RA---NCP'
CTYPE2  = 'DEC--NCP'
CTYPE3  = 'FELO-HEL'
CRVAL1  = 692100.0
CRVAL2  = 98640.0
CRVAL3  = 5569.27104
RESTFRQ = 1.42040575E9
DATE-AVG= '1957/02/15 02:10:00'
DATE-END= '1957/02/15 03:10:00'
BEPOCH  = 1957.124382563
MJD-BEG = 35884.048611
OBSGEO-L= 148.263510
OBSGEO-B= -32.998406
OBSGEO-H= 411.793
EQUINOX = 1950.0
SPECSYS = 'BARYCENT'";

#[test]
fn wcslib_twcsfix() {
    let mut params = parse(TWCSFIX);
    params.set_velref(2).unwrap();
    assert!(params.clone().set().is_err());
    let report = params
        .fix(&FixOptions {
            ambiguous_units: AmbiguousUnits::AS_TIME,
            image_size: None,
        })
        .unwrap();

    // Status values and messages in the expected output of the C test.
    let expected = wcslib_test_text("twcsfix.out");
    assert!(expected.contains("wcsfix status returns: (-1, 0, 0, 0, 0, 0, -1)"));
    assert_eq!(report[Fixer::Cd], FixOutcome::NoChange);
    assert_eq!(message(&report[Fixer::Celestial]), "Success");
    assert_eq!(report[Fixer::Cylindrical], FixOutcome::Skipped);
    for fixer in [
        Fixer::Date,
        Fixer::Observatory,
        Fixer::Unit,
        Fixer::Spectral,
    ] {
        let start = format!("INFORMATIVE message from {fixer}() at line ");
        let (_, rest) = expected.split_once(&start).unwrap();
        let (_, rest) = rest.split_once(":\n").unwrap();
        let (text, _) = rest.split_once(".\n\n").unwrap();
        assert!(report[fixer].is_changed());
        assert_eq!(message(&report[fixer]), text, "{fixer}");
    }

    let wcs = params.set().unwrap();
    assert_eq!(wcs.ctype(), ["RA---SIN", "DEC--SIN", "VOPT-F2W"]);
    assert_eq!(wcs.cunit(), ["deg", "deg", "m/s"]);
    assert_eq!(wcs.specsys(), "BARYCENT");
    let pv = wcs.pv();
    assert_eq!([pv[0].axis, pv[0].index], [2, 1]);
    assert_eq!([pv[1].axis, pv[1].index], [2, 2]);
    close(&[pv[0].value, pv[1].value], &[0.0, 1.9292], 5e-5);
    // The last lines of twcsfix.out, with their number of digits.
    let world = wcs
        .pixel_to_world(&[1000.0, 1000.0, 1.0], PixelOrigin::FitsOneBased)
        .unwrap();
    close(&world.coords[..2], &[191.964631, 27.650355], 5e-7);
    close(&world.coords[2..], &[5_569_271.04], 5e-3);
}

#[test]
fn dates() {
    let mut params = parse(
        "CTYPE1  = 'X       '\nDATE-OBS= '1999-12-31T12:00:00'\nMJD-BEG = 51544.5\n\
         MJD-OBS = 51543.0",
    );
    let outcome = params.fix_dates();
    assert!(!outcome.is_changed());
    assert_eq!(
        message(&outcome),
        "Invalid parameter values: MJD-OBS and DATE-OBS are inconsistent.\n\
         Set DATE-BEG to '2000-01-01T12:00:00' from MJD-BEG"
    );
    let Some(Error::Library(error)) = outcome.error() else {
        panic!("{outcome:?}")
    };
    assert_eq!(error.kind, ErrorKind::InvalidParameter);
    assert_eq!((error.function, error.status), ("datfix", 5));
    // A time out of range changes nothing.
    for time in ["00:00:nan", "00:00:inf", "00:00:1e300", "99:99:99"] {
        let date = format!("2000/01/01T{time}");
        let mut params = parse(&format!("CTYPE1  = 'X       '\nDATE-OBS= '{date}'"));
        let outcome = params.fix_dates();
        assert!(outcome.error().is_some());
        assert!(message(&outcome).starts_with("Invalid time"), "{outcome}");
        let keywords = params.time_keywords();
        assert_eq!((keywords.dateobs, keywords.mjdobs), (date, None));
    }
    // So does a date that does not exist.
    for date in ["2000-99-99", "1900-02-29", "31/04/99", "0000-00-00"] {
        let mut params = parse(&format!("CTYPE1  = 'X       '\nDATE-OBS= '{date}'"));
        let expected = format!("Invalid date in DATE-OBS '{date}'");
        assert_eq!(message(&params.fix_dates()), expected);
        let keywords = params.time_keywords();
        assert_eq!((&*keywords.dateobs, keywords.mjdobs), (date, None));
    }
    let mut params = parse("CTYPE1  = 'X       '\nMJD-OBS = 51543.9999999999");
    assert_eq!(
        message(&params.fix_dates()),
        "Set DATE-OBS to '2000-01-01' from MJD-OBS"
    );
    // MJDREFF is optional.
    let mut params = parse("CTYPE1  = 'X       '\nDATEREF = '2000-01-01'\nMJDREFI = 51544");
    let before = params.time_keywords();
    assert_eq!(params.fix_dates(), FixOutcome::NoChange);
    assert_eq!(params.time_keywords(), before);

    // A repaired value needs no repair.
    let mut params = parse("CTYPE1  = 'X       '\nDATE-OBS= '31/12/99'");
    assert!(params.fix_dates().is_changed());
    assert_eq!(params.fix_dates(), FixOutcome::NoChange);
}

#[test]
fn observatory() {
    // On the equator at longitude 90 degrees, on the IAU (1976) ellipsoid.
    let mut params = parse(
        "CTYPE1  = 'X       '\nOBSGEO-L= 90.0\nOBSGEO-B= 0.0\nOBSGEO-H= 100.0\nOBSGEO-Z= 0.0",
    );
    let rejected = params.fix_observatory(IncompleteTriplet::Reject);
    assert!(message(&rejected).starts_with("Partially undefined Cartesian"));
    assert_eq!(
        message(&params.fix_observatory(IncompleteTriplet::Complete)),
        "Set OBSGEO-X to        0.000 from OBSGEO-[LBH].\n\
         Set OBSGEO-Y to  6378240.000 from OBSGEO-[LBH]"
    );

    // The geocentre has no longitude and latitude, a pole has.
    let mut params = parse("CTYPE1  = 'X       '\nOBSGEO-X= 0.0\nOBSGEO-Y= 0.0\nOBSGEO-Z= 0.0");
    assert_eq!(
        params.fix_observatory(IncompleteTriplet::Complete),
        FixOutcome::NoChange
    );
    let keywords = params.observer_keywords();
    assert_eq!(
        [keywords.obsgeo_l, keywords.obsgeo_b, keywords.obsgeo_h],
        [None; 3]
    );
    let mut params =
        parse("CTYPE1  = 'X       '\nOBSGEO-X= 0.0\nOBSGEO-Y= 0.0\nOBSGEO-Z= -6359600.0");
    assert!(
        params
            .fix_observatory(IncompleteTriplet::Complete)
            .is_changed()
    );
    assert_eq!(params.observer_keywords().obsgeo_b, Some(-90.0));

    // A wrong value in the incomplete triplet.
    let params = parse(
        "CTYPE1  = 'X       '\nOBSGEO-L= 90.0\nOBSGEO-B= 0.0\nOBSGEO-H= 100.0\nOBSGEO-Z= 1000.0",
    );
    let mut replaced = params.clone();
    assert!(
        replaced
            .fix_observatory(IncompleteTriplet::Replace)
            .is_changed()
    );
    assert_eq!(replaced.observer_keywords().obsgeo_z, Some(0.0));
    let report = params.clone().fix(&FixOptions::default()).unwrap();
    assert_eq!(
        message(&report[Fixer::Observatory]),
        "Observatory coordinates inconsistent by 1000.0 metres"
    );
}

#[test]
fn units_and_cd_matrix() {
    let mut params =
        parse("CTYPE1  = 'X       '\nCTYPE2  = 'Y       '\nCUNIT1  = 'KM/S    '\nCD1_1   = 2.0");
    // S stands for siemens unless the caller says otherwise.
    assert!(params.fix_units(AmbiguousUnits::KEEP).is_changed());
    assert_eq!(params.cunit(), ["km/S", ""]);
    assert!(params.fix_units(AmbiguousUnits::AS_TIME).is_changed());
    assert_eq!(params.cunit(), ["km/s", ""]);

    // One option per letter.
    for (letter, unit, ambiguous) in [
        ("S", "s", [true, false, false]),
        ("H", "h", [false, true, false]),
        ("D", "d", [false, false, true]),
    ] {
        let mut time = WcsParams::new(1).unwrap();
        time.set_cunit(&[letter]).unwrap();
        let [seconds, hours, days] = ambiguous.map(|flag| !flag);
        let other = AmbiguousUnits {
            seconds,
            hours,
            days,
        };
        assert_eq!(time.fix_units(other), FixOutcome::NoChange);
        let [seconds, hours, days] = ambiguous;
        let this = AmbiguousUnits {
            seconds,
            hours,
            days,
        };
        assert!(time.fix_units(this).is_changed());
        assert_eq!(time.cunit(), [unit]);
    }

    assert!(params.clone().set().is_err());
    assert!(params.fix_cd().is_changed());
    assert_eq!(params.cd().unwrap(), [2.0, 0.0, 0.0, 1.0]);
    params.set().unwrap();
}

#[test]
fn failure_keeps_the_values() {
    let text = "CTYPE1  = 'RA---NCP'\nCTYPE2  = 'DEC--NCP'\nCUNIT1  = 'arcsec  '\n\
                CUNIT2  = 'arcsec  '\nCRVAL1  = 3600.0";
    // NCP is undefined for a reference point on the equator.
    let mut params = parse(text);
    let outcome = params.fix_projection();
    assert_eq!(
        message(&outcome),
        "Invalid projection: NCP blows up on the equator"
    );
    assert_eq!(params.cunit(), ["arcsec", "arcsec"]);
    assert_eq!(params.crval(), [3600.0, 0.0]);

    let mut report = params.fix(&FixOptions::default()).unwrap();
    assert_eq!(report.errors().count(), 1);
    assert!(!report.is_changed());
    assert!(
        report
            .to_string()
            .starts_with("celfix: WCSLIB celfix failed")
    );
    params.set_crval(&[3600.0, 7200.0]).unwrap();
    report = params.fix(&FixOptions::default()).unwrap();
    assert_eq!(report.to_string(), "celfix: Success");

    // No setup is possible without the lookup table.
    let mut params = parse("CTYPE1  = 'RA---CAR'\nCTYPE2  = 'DEC--CAR'");
    params.set_ctype(&["RA---CAR", "WAVE-TAB"]).unwrap();
    assert!(matches!(
        params.fix_projection().error(),
        Some(Error::UnsupportedHeader(_))
    ));
}

/// Section 7.3.4 of WCS Paper I: a map of the whole sky with the reference
/// point at its edge, so that native longitudes run from -360 to 0 degrees.
const WHOLE_SKY: &str = "\
CTYPE1  = 'RA---CAR'
CTYPE2  = 'DEC--CAR'
CRPIX1  = 0.5
CRPIX2  = 90.5
CDELT1  = -1.0
CDELT2  = 1.0
CRVAL1  = 30.0";

#[test]
fn image_size_is_checked() {
    let mut params = parse(WHOLE_SKY);
    for size in [&[360][..], &[360, 180, 1], &[], &[360, usize::MAX]] {
        assert!(matches!(
            params.fix_cylindrical(size),
            Err(Error::InvalidArgument(_))
        ));
        assert!(
            params
                .fix(&FixOptions {
                    image_size: Some(size.to_vec()),
                    ..FixOptions::default()
                })
                .is_err()
        );
    }
    // The left half of the map needs no repair.
    assert_eq!(
        params.fix_cylindrical(&[180, 180]).unwrap(),
        FixOutcome::NoChange
    );
}

#[test]
fn split_cd_keeps_the_transformation() {
    // Spectral axis first in the pixels, a rotated image behind it.
    let (sin, cos) = 20_f64.to_radians().sin_cos();
    let mut params = WcsParams::new(3).unwrap();
    params.set_ctype(&["RA---TAN", "DEC--TAN", "FREQ"]).unwrap();
    params.set_crpix(&[1.0, 50.0, 60.0]).unwrap();
    params.set_crval(&[83.6, 22.0, 1.4e9]).unwrap();
    #[rustfmt::skip]
    params.set_cd(&[
        0.0, -0.01 * cos, 0.02 * sin,
        0.0,  0.01 * sin, 0.02 * cos,
        1e6,  0.0,        0.0,
    ]).unwrap();
    let pixels = [1.0, 50.0, 60.0, 3.0, 10.0, 90.0];
    let expected = params
        .clone()
        .set()
        .unwrap()
        .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
        .unwrap();

    let mut split = params.clone();
    assert!(split.split_cd(SplitCdOptions::default()).unwrap().is_some());
    assert_eq!(split.cd(), None);
    let world = split
        .set()
        .unwrap()
        .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
        .unwrap();
    close(&world.coords, &expected.coords, 1e-5);

    let mut permuted = params.clone();
    let options = SplitCdOptions {
        permute_axes: true,
        ..SplitCdOptions::default()
    };
    permuted.split_cd(options).unwrap();
    assert_eq!(permuted.ctype(), ["FREQ", "RA---TAN", "DEC--TAN"]);
    let world = permuted
        .set()
        .unwrap()
        .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
        .unwrap();
    for (row, expected) in world.coords.chunks(3).zip(expected.coords.chunks(3)) {
        close(&row[1..], &expected[..2], 1e-10);
        close(&row[..1], &expected[2..], 1e-5);
    }

    // PCi_j is only touched on request.
    let mut params = WcsParams::new(2).unwrap();
    params.set_pc(&[2.0, 0.0, 0.0, 4.0]).unwrap();
    assert!(params.split_cd(SplitCdOptions::default()).is_err());
    let options = SplitCdOptions {
        recompose_pc: true,
        ..SplitCdOptions::default()
    };
    assert_eq!(params.split_cd(options).unwrap(), None);
    assert_eq!(params.cdelt(), [2.0, 4.0]);
    assert_eq!(params.pc(), [1.0, 0.0, 0.0, 1.0]);
}

/// Values far from any standard. Nothing here may panic, and every value
/// that a fixer cannot repair is an error in the report.
#[test]
fn malformed_values() {
    let filler = "%s%n".repeat(17);
    let long = format!("2000/01/01{}", "x".repeat(58));
    let dates = [
        "2000-13-45T99:99:99",
        "2000-01-01T",
        "0000-00-00",
        "9999-99-99T99:99:99.999999999999999999999999999999",
        "----------",
        "1",
        "99/99/9999",
        &long,
        &filler,
    ];
    let numbers = [
        "0.0",
        "-0.0",
        "1E300",
        "-1E300",
        "1E-300",
        "987654321.0",
        "1E12",
    ];
    let units = [
        "DEG%s%n",
        "%",
        "[",
        "((((((((",
        &"KM ".repeat(22),
        &filler,
        &"D".repeat(68),
    ];
    let keys = ["DATEREF ", "DATE-OBS", "DATE-BEG", "DATE-AVG", "DATE-END"];
    let options = FixOptions {
        ambiguous_units: AmbiguousUnits::AS_TIME,
        image_size: Some(vec![usize::try_from(i32::MAX).unwrap(), 0]),
    };
    let fix = |text: &str| {
        let mut params = parse(&format!(
            "CTYPE1  = 'RA---CAR'\nCTYPE2  = 'DEC--CAR'\n{text}"
        ));
        let report = params.fix(&options).unwrap();
        assert!(!report.to_string().is_empty());
        // The struct stays usable.
        let _ = params.fix(&options).unwrap();
        let _ = params.split_cd(SplitCdOptions {
            recompose_pc: true,
            permute_axes: true,
        });
        let _ = params.set();
        report
    };

    for date in dates {
        for key in keys {
            let _ = fix(&format!("{key}= '{date}'"));
        }
        // The combined messages are long.
        let _ = fix(&keys.map(|key| format!("{key}= '{date}'")).join("\n"));
    }
    for number in numbers {
        for keys in [
            &["MJDREF  ", "MJD-OBS ", "MJD-BEG ", "MJD-AVG ", "MJD-END "][..],
            &["JEPOCH  ", "BEPOCH  "],
            &["OBSGEO-X", "OBSGEO-Y", "OBSGEO-Z"],
            &["OBSGEO-L", "OBSGEO-B", "OBSGEO-H"],
            &["OBSGEO-X", "OBSGEO-B"],
            &["CRPIX1  "],
            &["CDELT1  "],
            &["CRVAL2  "],
        ] {
            let text: Vec<_> = keys.iter().map(|key| format!("{key}= {number}")).collect();
            let _ = fix(&text.join("\n"));
        }
    }
    for unit in units {
        let _ = fix(&format!("CUNIT1  = '{unit}'\nCUNIT2  = '{unit}'"));
    }
    let report = fix("OBSGEO-X= 0.0\nOBSGEO-Y= 0.0\nOBSGEO-Z= 0.0");
    assert_eq!(report[Fixer::Observatory], FixOutcome::NoChange);
    let report = fix("MJD-OBS = 1E12");
    assert!(report[Fixer::Date].error().is_some());

    let mut params = WcsParams::new(20).unwrap();
    let mut ctype = vec![""; 20];
    (ctype[0], ctype[1]) = ("RA---CAR", "DEC--CAR");
    params.set_ctype(&ctype).unwrap();
    assert!(params.fix_cylindrical(&[1; 20]).unwrap().error().is_some());
}

/// Repairs that depend on the fixes in the bundled WCSLIB.
#[cfg(wcslib_fixes)]
mod with_fixes {
    use super::*;

    #[test]
    fn whole_sky_with_the_reference_point_at_the_edge() {
        let mut params = parse(WHOLE_SKY);
        let pixels: Vec<_> = (0..52).flat_map(|i| [f64::from(1 + 7 * i), 40.0]).collect();
        let before = params.clone().set().unwrap();
        let before = before
            .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
            .unwrap();
        assert!(before.rows().any(|row| row.is_err()));

        assert!(params.fix_cylindrical(&[360, 180]).unwrap().is_changed());
        close(params.crpix(), &[180.5, 90.5], 1e-10);
        let world = params
            .set()
            .unwrap()
            .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
            .unwrap();
        for (row, pixel) in world.rows().zip(pixels.chunks(2)) {
            let row = row.unwrap();
            let longitude = 30.0 - (pixel[0] - 0.5);
            assert!(
                (row[0] - longitude)
                    .rem_euclid(360.0)
                    .min((longitude - row[0]).rem_euclid(360.0))
                    < 1e-10
            );
            assert!((row[1] + 50.5).abs() < 1e-10);
        }
    }

    /// Angle between two rows that start with longitude and latitude.
    fn separation(a: &[f64], b: &[f64]) -> f64 {
        let vector = |row: &[f64]| {
            let (sin, cos) = row[1].to_radians().sin_cos();
            let (y, x) = row[0].to_radians().sin_cos();
            [cos * x, cos * y, sin]
        };
        let (a, b) = (vector(a), vector(b));
        let chord: f64 = a.iter().zip(b).map(|(x, y)| (x - y).powi(2)).sum();
        chord.sqrt().to_degrees()
    }

    /// Repair and compare the sky positions of pixels that are valid without.
    fn repair_keeps_positions(params: &WcsParams, size: &[usize]) {
        let mut pixels = Vec::new();
        for step in 0..20 {
            let position = |(axis, &length): (usize, &usize)| {
                1.0 + (length - 1) as f64 * f64::from((step * (axis as u32 + 1)) % 20) / 20.0
            };
            pixels.extend(size.iter().enumerate().map(position));
        }
        let transform = |params: WcsParams| {
            let wcs = params.set().unwrap();
            wcs.pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
                .unwrap()
        };
        let before = transform(params.clone());
        let mut repaired = params.clone();
        // The report runs the repair if it has the image size.
        let report = repaired
            .fix(&FixOptions {
                image_size: Some(size.to_vec()),
                ..FixOptions::default()
            })
            .unwrap();
        assert!(report[Fixer::Cylindrical].is_changed(), "{report:?}");
        let after = transform(repaired);
        let mut compared = 0;
        for (before, after) in before.rows().zip(after.rows()) {
            let after = after.unwrap();
            if let Ok(before) = before {
                assert!(separation(before, after) < 1e-9, "{before:?} {after:?}");
                compared += 1;
            }
        }
        assert!((3..20).contains(&compared), "{compared}");
    }

    fn cylindrical(projection: &str) -> WcsParams {
        let mut params = WcsParams::new(2).unwrap();
        params
            .set_ctype(&[format!("RA---{projection}"), format!("DEC--{projection}")])
            .unwrap();
        params.set_crpix(&[-60.0, 20.0]).unwrap();
        params.set_cdelt(&[-1.0, 1.0]).unwrap();
        params.set_crval(&[30.0, 40.0]).unwrap();
        params
    }

    #[test]
    fn cylindrical_repair_keeps_every_position() {
        for projection in ["CAR", "MER", "CEA", "CYP"] {
            for lonpole in [None, Some(-20.0), Some(37.0)] {
                for rotation in [0.0, 5.0] {
                    let mut params = cylindrical(projection);
                    params.set_lonpole(lonpole).unwrap();
                    params.set_crota(&[0.0, rotation]).unwrap();
                    repair_keeps_positions(&params, &[200, 40]);
                }
            }
        }
        // PV1_3 takes the place of LONPOLE.
        let pv = |index, value| PvCard {
            axis: 1,
            index,
            value,
        };
        let mut params = cylindrical("CAR");
        params.set_pv(&[pv(3, 50.0)]).unwrap();
        repair_keeps_positions(&params, &[200, 40]);

        // Celestial axes on the pixel axes 2 and 3, and 3 and 1.
        for (pc, crpix, size) in [
            (
                [0., 1., 0., 0., 0., 1., 1., 0., 0.],
                [1., -60., 20.],
                [4, 200, 40],
            ),
            (
                [0., 0., 1., 1., 0., 0., 0., 1., 0.],
                [20., 1., -60.],
                [40, 4, 200],
            ),
        ] {
            let mut params = WcsParams::new(3).unwrap();
            params.set_ctype(&["RA---CAR", "DEC--CAR", "X"]).unwrap();
            params.set_pc(&pc).unwrap();
            params.set_cdelt(&[-1., 1., 1.]).unwrap();
            params.set_crpix(&crpix).unwrap();
            params.set_crval(&[30., 0., 5.]).unwrap();
            repair_keeps_positions(&params, &size);
        }

        // Another fiducial point and distortions are an error.
        for cards in [&[pv(1, 20.0)][..], &[pv(0, 1.0), pv(1, 20.0), pv(2, 10.0)]] {
            let mut params = cylindrical("CAR");
            params.set_pv(cards).unwrap();
            let outcome = params.fix_cylindrical(&[200, 40]).unwrap();
            assert!(message(&outcome).contains("fiducial point"), "{outcome}");
            assert_eq!(params.crpix(), [-60.0, 20.0]);
        }
        let mut params = parse(
            "CTYPE1  = 'RA---CAR-SIP'\nCTYPE2  = 'DEC--CAR-SIP'\nCRPIX1  = -60.0\n\
             CRPIX2  = 20.0\nCDELT1  = -1.0\nA_ORDER = 2\nB_ORDER = 2\nA_2_0   = 1.0E-4\n\
             B_0_2   = 1.0E-4",
        );
        let outcome = params.fix_cylindrical(&[200, 40]).unwrap();
        assert!(message(&outcome).contains("distortions"), "{outcome}");
    }

    #[test]
    fn five_dates() {
        let keys = ["DATEREF ", "DATE-OBS", "DATE-BEG", "DATE-AVG", "DATE-END"];
        let text = keys.map(|key| format!("{key}= '2000/01/01 01:02:03.456789'"));
        let mut params = parse(&format!("CTYPE1  = 'X       '\n{}", text.join("\n")));
        let outcome = params.fix_dates();
        assert_eq!(message(&outcome).lines().count(), 10);
        assert!(message(&outcome).ends_with("to '2000-01-01T01:02:03.456789'"));

        // MJDREFI alone.
        let mut params = parse("CTYPE1  = 'X       '\nMJDREFI = 50000");
        assert_eq!(
            message(&params.fix_dates()),
            "Set DATEREF to '1995-10-10' from MJDREF"
        );

        // A date without a time is midnight.
        let mut params =
            parse("CTYPE1  = 'X       '\nDATE-OBS= '2000-01-01T12:00:00'\nDATE-END= '2000-01-02'");
        assert_eq!(
            message(&params.fix_dates()),
            "Set MJD-OBS to 51544.500000 from DATE-OBS.\nSet MJD-END to 51545.000000 from DATE-END"
        );
    }
}
