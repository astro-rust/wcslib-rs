//! Distortions in headers and on their own, against the tests of WCSLIB.

mod common;

use common::{cards, keyrec_cards, wcslib_test_text};
use wcslib::compare::CompareOptions;
use wcslib::distortion::{
    AxisDistortion, Distortion, DistortionKind, DistortionParams, Domain, RecordValue, Sampling,
    Stage,
};
use wcslib::error::{ErrorKind, LibraryError};
use wcslib::header::{ParseOptions, WcsHeader};
use wcslib::linear::Linear;
use wcslib::{AxisSelector, CelestialWcs, Error, PixelOrigin, Wcs};

const FITS: PixelOrigin = PixelOrigin::OneBased;
/// Absolute (pixels) and relative tolerance `ATOL` and `FTOL` of `tdis1.c`. As
/// there, the relative one applies to pixel coordinates above 1.
const CLOSURE: (f64, f64) = (1e-9, 1e-10);

/// Closure tolerances for the two headers where `tdis1.c` exceeds its own.
///
/// `disx2p` stops at a residual of 1e-13, relative for coordinates above 1.
/// For TNX that is 1e-13 degrees at 7.4e-5 degrees per pixel, 1.4e-9 pixels.
/// For DSS the coordinates are offsets of some 5000 pixels from the plate
/// center, which gives 5e-10 pixels, also where the pixel coordinate is small.
const CLOSURE_TNX: (f64, f64) = (2e-9, f64::INFINITY);
const CLOSURE_DSS: (f64, f64) = (1e-9, f64::INFINITY);

/// Closure of the full transformation in pixels: that of the distortion with
/// the rounding of the projection.
const CLOSURE_SKY: f64 = 3e-9;
/// The deprojection of ZPN stops at a residual of 1e-13 radians, 8e-8 pixels
/// in `ZPX.keyrec`.
const CLOSURE_SKY_ZPX: f64 = 1e-7;

fn wcs(file: &str, key: char) -> Wcs {
    WcsHeader::parse_cards(&keyrec_cards(file), &ParseOptions::default())
        .and_then(|header| header.wcs(key))
        .unwrap_or_else(|error| panic!("{file} {key:?}: {error}"))
}

/// Pixels of a grid over an image, about `points` in each direction.
fn grid(size: [u32; 2], points: u32) -> Vec<f64> {
    let axis = |size: u32| (1..=size).step_by((size / points).max(1) as usize);
    axis(size[1])
        .flat_map(|y| axis(size[0]).flat_map(move |x| [f64::from(x), f64::from(y)]))
        .collect()
}

/// `C/test/tdis1.c`: closure of the linear part with its distortion.
#[test]
fn pixels_close_through_every_distortion() {
    for (file, size, prior, sequent) in [
        ("TPV7.keyrec", [8192, 8192], None, Some(DistortionKind::Tpv)),
        (
            "SIPTPV.keyrec",
            [2048, 4096],
            Some(DistortionKind::Sip),
            None,
        ),
        ("DSS.keyrec", [891, 893], None, Some(DistortionKind::Dss)),
        ("TNX.keyrec", [400, 400], None, Some(DistortionKind::Tnx)),
        ("ZPX.keyrec", [512, 512], None, Some(DistortionKind::Zpx)),
    ] {
        let wcs = wcs(file, ' ');
        let kind = |params: Option<DistortionParams>| {
            params.map(|params| params.axes[0].clone().unwrap().kind)
        };
        assert_eq!(kind(wcs.prior_distortion()), prior, "{file}");
        assert_eq!(kind(wcs.sequent_distortion()), sequent, "{file}");

        let pixels = grid(size, 100);
        let linear = wcs.to_linear().unwrap();
        assert!(!linear.is_affine());
        assert_eq!(linear.prior_distortion(), wcs.prior_distortion());
        assert_eq!(linear.sequent_distortion(), wcs.sequent_distortion());
        let image = linear.pixel_to_intermediate(&pixels, FITS).unwrap();
        let closed = linear.intermediate_to_pixel(image.values(), FITS).unwrap();
        let tolerance = match file {
            "TNX.keyrec" => CLOSURE_TNX,
            "DSS.keyrec" => CLOSURE_DSS,
            _ => CLOSURE,
        };
        assert_closed(file, &pixels, closed.values(), tolerance);

        let world = wcs.pixel_to_world(&pixels, FITS).unwrap();
        assert!(world.all_valid(), "{file}");
        // The image type gives the same, longitude first as in these headers.
        let image = CelestialWcs::from_header_cards(&keyrec_cards(file)).unwrap();
        let sky = image
            .pixel_to_world(pixels.as_chunks::<2>().0, FITS)
            .unwrap();
        for (sky, world) in sky.rows().zip(world.values().as_chunks::<2>().0) {
            assert_eq!(sky, Ok(*world), "{file}");
        }
        let closed = wcs.world_to_pixel(world.values(), FITS).unwrap();
        let tolerance = if file == "ZPX.keyrec" {
            CLOSURE_SKY_ZPX
        } else {
            CLOSURE_SKY
        };
        for (pixel, closed) in pixels.iter().zip(closed.values()) {
            assert!(
                (pixel - closed).abs() < tolerance,
                "{file}: {pixel} {closed}"
            );
        }
    }
}

/// The parameters of a header describe the same function on their own.
#[test]
fn a_distortion_of_a_header_can_be_built_again() {
    for file in ["TPV7", "SIPTPV", "DSS", "TNX", "ZPX"] {
        let wcs = wcs(&format!("{file}.keyrec"), ' ');
        let mut linear = Linear::new(wcs.crpix(), wcs.pc(), wcs.cdelt()).unwrap();
        for params in [wcs.prior_distortion(), wcs.sequent_distortion()]
            .into_iter()
            .flatten()
        {
            let distortion = Distortion::new(&params).unwrap();
            assert_eq!(distortion.params(), params, "{file}");
            linear = linear.with_distortion(distortion).unwrap();
        }
        let pixels = [1.0, 1.0, 300.0, 200.0];
        let steps = wcs.pixel_to_world_steps(&pixels, FITS).unwrap();
        let image = linear.pixel_to_intermediate(&pixels, FITS).unwrap();
        for (actual, expected) in image.values().iter().zip(steps.intermediate()) {
            assert!((actual - expected).abs() < 1e-12, "{file}");
        }
    }
}

fn assert_closed(file: &str, pixels: &[f64], closed: &[f64], tolerance: (f64, f64)) {
    assert_eq!(pixels.len(), closed.len());
    for (pixel, closed) in pixels.iter().zip(closed) {
        let residual = (pixel - closed).abs();
        assert!(
            residual <= tolerance.0 && (*pixel <= 1.0 || residual / pixel <= tolerance.1),
            "{file}: {pixel} {closed}"
        );
    }
}

/// `C/test/tdis1.c`: TPV written as a general polynomial gives the same.
#[test]
fn tpv_agrees_with_the_general_polynomial() {
    // Powers of x, y and r in each term of TPV.
    let mut powers = vec![[0, 0, 0]];
    for degree in 1..=7 {
        powers.extend((0..=degree).map(|y| [degree - y, y, 0]));
        if degree % 2 == 1 {
            powers.push([0, 0, degree]);
        }
    }
    assert_eq!(powers.len(), 40);

    let wcs = wcs("TPV7.keyrec", ' ');
    let tpv = wcs.sequent_distortion().unwrap();
    let mut general = DistortionParams::new(Stage::Sequent, 2);
    for (axis, source) in tpv.axes.iter().enumerate() {
        let source = source.as_ref().unwrap();
        let axis_number = i32::try_from(axis).unwrap() + 1;
        let terms = source.records.iter().filter_map(|record| {
            let term: usize = record.field.strip_prefix("TPV.")?.parse().unwrap();
            Some((powers[term], record.value.as_f64()))
        });
        let mut target = AxisDistortion::new(DistortionKind::GeneralPolynomial)
            .with("NAXES", 2)
            .with("AXIS.1", axis_number)
            .with("AXIS.2", 3 - axis_number)
            .with("DOCORR", 0)
            .with("NAUX", 1)
            .with("AUX.1.COEFF.0", 0.0)
            .with("AUX.1.POWER.0", 0.5)
            .with("AUX.1.COEFF.1", 1.0)
            .with("AUX.1.POWER.1", 2.0)
            .with("AUX.1.COEFF.2", 1.0)
            .with("AUX.1.POWER.2", 2.0)
            .with("NTERMS", i32::try_from(terms.clone().count()).unwrap());
        for (index, ([x, y, r], coefficient)) in terms.enumerate() {
            let term = format!("TERM.{}", index + 1);
            target = target
                .with(&format!("{term}.COEFF"), coefficient)
                .with(&format!("{term}.VAR.1"), x)
                .with(&format!("{term}.VAR.2"), y)
                .with(&format!("{term}.AUX.1"), r);
        }
        general.axes[axis] = Some(target);
    }

    let linear = Linear::new(wcs.crpix(), wcs.pc(), wcs.cdelt()).unwrap();
    let general = linear
        .with_distortion(Distortion::new(&general).unwrap())
        .unwrap();
    let pixels = grid([8192, 8192], 60);
    let actual = general.pixel_to_intermediate(&pixels, FITS).unwrap();
    let expected = wcs.pixel_to_world_steps(&pixels, FITS).unwrap();
    for (actual, expected) in actual.values().iter().zip(expected.intermediate()) {
        assert!(
            (actual - expected).abs() <= CLOSURE.0,
            "{actual} {expected}"
        );
    }
    let closed = general
        .intermediate_to_pixel(actual.values(), FITS)
        .unwrap();
    assert_closed("Polynomial", &pixels, closed.values(), CLOSURE);
}

/// `C/test/tdis3`: intermediate and world coordinates of image corners, for
/// ten descriptions of one image and three other conventions.
#[test]
fn image_corners_agree_with_wcslibs_reference_output() {
    let output = wcslib_test_text("tdis3.out");
    let mut transformation = None;
    let mut pixel = Vec::new();
    let mut steps = None;
    let mut compared = 0;
    for line in output.lines() {
        let numbers = |text: &str| -> Vec<f64> {
            text.split(',')
                .map(|value| value.trim().parse().unwrap())
                .collect()
        };
        if let Some(name) = line.strip_prefix("Using ") {
            let (file, alternate) = name.split_once(" alternate ").unwrap();
            let index: usize = alternate.trim_end_matches(':').parse().unwrap();
            // The alternates of SIPTPV.keyrec in the order of the header.
            let key = b" ABCPQRSTU"[index].into();
            transformation = Some(wcs(&format!("{file}.keyrec"), key));
        } else if let Some((_, text)) = line.split_once(": Pixel:") {
            pixel = numbers(text);
            let wcs = transformation.as_ref().unwrap();
            steps = Some(wcs.pixel_to_world_steps(&pixel, FITS).unwrap());
        } else if let Some((name, text)) = line.split_once(':')
            && matches!(name, "Image" | "World")
        {
            let steps = steps.as_ref().unwrap();
            let actual = if name == "Image" {
                steps.intermediate()
            } else {
                steps.values()
            };
            for (actual, expected) in actual.iter().zip(numbers(text)) {
                // Half of the last digit in the file.
                assert!(
                    (actual - expected).abs() < 5.1e-7,
                    "{name} of {pixel:?}: {actual} {expected}"
                );
                compared += 1;
            }
        }
    }
    assert_eq!(compared, 13 * 4 * 4);
}

/// `C/test/tdis2.c`: statistics of SIP on the first two of four axes.
#[test]
fn statistics_agree_with_wcslibs_reference_output() {
    let output = wcslib_test_text("tdis2.out");
    let (_, table) = output.split_once("Initial linwarp()").unwrap();
    let expected: Vec<f64> = table
        .lines()
        .skip(1)
        .take(15)
        .map(|line| {
            let (_, value) = line.split_once(':').unwrap();
            value.trim_end_matches("pixels").trim().parse().unwrap()
        })
        .collect();

    let wcs = wcs("SIP.keyrec", ' ');
    let domain = [
        Domain::new(1.0, 256.0),
        Domain::new(1.0, 256.0).sampled(Sampling::Points(256)),
        Domain::new(1.0, 1.0),
        Domain::new(1.0, 1.0).sampled(Sampling::Points(5)),
    ];
    let statistics = wcs.distortion_statistics(&domain, FITS).unwrap();
    assert_eq!(statistics.samples, 65536);
    let all: Vec<_> = statistics.axes.iter().chain([&statistics.total]).collect();
    let actual = [
        all.iter().map(|m| m.max).collect::<Vec<_>>(),
        all.iter().map(|m| m.mean).collect(),
        all.iter().map(|m| m.rms).collect(),
    ]
    .concat();
    for (actual, expected) in actual.iter().zip(&expected) {
        assert!((actual - expected).abs() < 5.1e-6, "{actual} {expected}");
    }

    // The distortion alone gives the same measures.
    let params = wcs.prior_distortion().unwrap();
    let distortion = Distortion::new(&params).unwrap();
    assert_eq!(distortion.params(), params);
    let alone = distortion.clone().statistics(&domain).unwrap();
    assert_eq!(alone, statistics);
    assert!(distortion.describe().unwrap().contains("SIP.FWD.1_1"));
    wcs.clone().write_distortion_as_tpd().unwrap();
    // A_DMAX and a coefficient of the header.
    let axis = params.axes[0].as_ref().unwrap();
    assert_eq!(axis.max_correction, 1.394);
    assert_eq!(axis.get("SIP.FWD.1_1"), Some(RecordValue::Float(2.1886e-5)));
    assert_eq!(params.axes[2], None);
}

#[test]
fn statistics_resolve_small_deviations_from_a_constant_offset() -> Result<(), Error> {
    // At x = 100 the correction is 0.1 + slope * y.
    let domain = [Domain::new(100.0, 100.0), Domain::new(1.0, 1024.0)];
    for slope in [0.0, 1e-9] {
        let mut params = DistortionParams::new(Stage::Sequent, 2);
        params.axes[0] = Some(
            AxisDistortion::new(DistortionKind::Tpd)
                .with("NAXES", 2)
                .with("TPD.FWD.4", 1e-5)
                .with("TPD.FWD.2", slope),
        );
        let stats = Distortion::new(&params)?.statistics(&domain)?;
        assert_eq!(stats.samples, 1024);
        let deviation = slope * ((1024.0_f64.powi(2) - 1.0) / 12.0).sqrt();
        for m in [&stats.axes[0], &stats.total] {
            assert!((m.mean - (0.1 + slope * 512.5)).abs() < 2e-13);
            assert!(
                (m.rms - deviation).abs() < 2e-13,
                "{} vs {deviation}",
                m.rms
            );
        }
    }
    Ok(())
}

fn tangent(code: &str, more: &str) -> Result<Wcs, Error> {
    Wcs::from_header_cards(&cards(&format!(
        "NAXIS   = 2\nCTYPE1  = 'RA---{code}'\nCTYPE2  = 'DEC--{code}'\n\
         CRPIX1  = 50.0\nCRPIX2  = 50.0\nCD1_1   = -0.01\nCD2_2   = 0.01\n\
         CRVAL1  = 150.0\nCRVAL2  = -30.0\n{more}"
    )))
}

fn intermediate(wcs: &Wcs, pixel: [f64; 2]) -> [f64; 2] {
    let steps = wcs.pixel_to_world_steps(&pixel, FITS).unwrap();
    assert_eq!(common::bits(steps.status()), [0]);
    [steps.intermediate()[0], steps.intermediate()[1]]
}

fn assert_near(actual: [f64; 2], expected: [f64; 2]) {
    let near = |i: usize| (actual[i] - expected[i]).abs() < 1e-14;
    assert!(near(0) && near(1), "{actual:?} {expected:?}");
}

#[test]
fn compare_ignores_sip_coefficients() -> Result<(), Error> {
    let sip = |a| {
        let terms = format!("A_ORDER = 2\nB_ORDER = 2\nA_2_0   = {a}\nB_0_2   = 1E-4");
        tangent("TAN-SIP", &terms)
    };
    let (a, b) = (sip(1e-4)?, sip(2e-4)?);
    assert!(a.compare(&b, CompareOptions::new(), 0.0)?);
    // At u = -10, SIP adds A_2_0 * 100 pixels before the scale of -0.01 deg/pixel.
    assert_near(intermediate(&a, [40.0, 50.0]), [0.0999, 0.0]);
    assert_near(intermediate(&b, [40.0, 50.0]), [0.0998, 0.0]);
    Ok(())
}

#[test]
fn conventions_apply_their_defaults() {
    // Missing PVi_1 is 1: TPV without parameters is TAN.
    let tpv = tangent("TPV", "").unwrap();
    assert_near(intermediate(&tpv, [1.0, 20.0]), [0.49, -0.3]);
    let shifted = tangent("TPV", "PV1_0   = 0.1\n").unwrap();
    assert_near(intermediate(&shifted, [1.0, 20.0]), [0.59, -0.3]);

    // SIP without an inverse polynomial. -SIP is not needed.
    let sip = tangent("TAN", "A_2_0   = 1.0E-3\nB_0_2   = 1.0E-3\n").unwrap();
    assert_near(intermediate(&sip, [40.0, 50.0]), [0.099, 0.0]);

    // Coefficients after a zero in WATi_nnn: 0, 0.01 x.
    let wat = |axis: u32, name: &str, x: &str| {
        format!("WAT{axis}_001= 'wtype=tnx {name} = \"3. 2. 2. 2. -1. 1. -1. 1. 0. {x} 0. \"'\n")
    };
    let more = wat(1, "lngcor", "0.01") + &wat(2, "latcor", "0.");
    let tnx = tangent("TNX", &more).unwrap();
    assert_near(intermediate(&tnx, [1.0, 20.0]), [0.4949, -0.3]);

    // Without WATi_nnn, TNX is TAN.
    let bare = tangent("TNX", "").unwrap();
    assert_near(intermediate(&bare, [1.0, 20.0]), [0.49, -0.3]);
    assert_eq!(bare.ctype(), ["RA---TAN", "DEC--TAN"]);

    // IRAF writes WATi_nnn for undistorted images too.
    let plain = tangent("TAN", "WAT1_001= 'wtype=tan axtype=ra'\n").unwrap();
    assert_near(intermediate(&plain, [1.0, 20.0]), [0.49, -0.3]);
    assert_eq!(plain.sequent_distortion(), None);
}

/// The polynomials of TPV are defined for degrees, but come before `CDELTia`.
#[test]
fn sequent_polynomials_come_before_the_scale() {
    let quadratic = "PV1_4   = 0.1\n";
    let with_cd = tangent("TPV", quadratic).unwrap();
    assert_near(
        intermediate(&with_cd, [1.0, 50.0]),
        [0.49 + 0.1 * 0.49 * 0.49, 0.0],
    );

    let with_cdelt = Wcs::from_header_cards(&cards(&format!(
        "NAXIS   = 2\nCTYPE1  = 'RA---TPV'\nCTYPE2  = 'DEC--TPV'\n\
         CRPIX1  = 50.0\nCRPIX2  = 50.0\nCDELT1  = -0.01\nCDELT2  = 0.01\n\
         CRVAL1  = 150.0\nCRVAL2  = -30.0\n{quadratic}"
    )))
    .unwrap();
    let pixels: f64 = -49.0;
    let expected = -0.01 * (pixels + 0.1 * pixels * pixels);
    let steps = with_cdelt.pixel_to_world_steps(&[1.0, 50.0], FITS).unwrap();
    assert!((steps.intermediate()[0] - expected).abs() < 1e-12);
}

/// Axis `i` of TPV multiplies `PVi_1` with its own coordinate, in any order of
/// the axes. The expected values follow from the formulas of TPV and TAN.
#[test]
fn tpv_follows_the_celestial_axes() {
    let header = "\
NAXIS   = 3
CTYPE1  = 'FREQ'
CTYPE2  = 'DEC--TPV'
CTYPE3  = 'RA---TPV'
CDELT2  = 0.1
CDELT3  = 0.1
CRVAL2  = 22.0
CRVAL3  = 83.0
PV3_2   = 0.01
";
    let cube = Wcs::from_header_cards(&cards(header)).unwrap();
    // Copies keep a distortion that only some axes have.
    for wcs in [cube.clone(), cube.to_params().unwrap().into_wcs().unwrap()] {
        let world = wcs.pixel_to_world(&[5.0, 10.0, 20.0], FITS).unwrap();
        let [frequency, latitude, longitude] = world.values()[..] else {
            panic!("expected three axes");
        };
        assert_eq!(frequency, 5.0);
        assert!((latitude - 22.984_952_222_194_47).abs() < 1e-12);
        assert!((longitude - 85.182_194_451_916_91).abs() < 1e-12);
    }
}

#[test]
fn unusable_distortions_are_errors() {
    // Records that do not describe a function.
    let base = || AxisDistortion::new(DistortionKind::Tpd).with("NAXES", 2);
    for axis in [
        AxisDistortion::new(DistortionKind::Tpd).with("TPD.FWD.4", 1.0),
        base().with("OFFSET.99", 1.0),
        base().with("AXIS.1", 99),
        base().with("TPD.FWD.60", 1.0),
        AxisDistortion::new(DistortionKind::Other("Lookup".into())).with("NAXES", 2),
    ] {
        let mut params = DistortionParams::new(Stage::Prior, 2);
        params.axes[0] = Some(axis);
        let error = Distortion::new(&params).unwrap_err();
        assert!(
            matches!(
                error,
                Error::Library(LibraryError {
                    kind: ErrorKind::InvalidParameter,
                    ..
                })
            ),
            "{error}"
        );
    }

    assert!(matches!(
        Distortion::new(&DistortionParams::new(Stage::Prior, 0)),
        Err(Error::InvalidArgument { what: "params", .. })
    ));

    // The limit is the same for all axes: WCSLIB would cut this field name behind
    // the keyword of an axis with two digits, such as `DP10.`.
    let mut params = DistortionParams::new(Stage::Prior, 2);
    params.axes[0] = Some(base().with(&"X".repeat(67), 1.0));
    let error = Distortion::new(&params).unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }), "{error}");

    // x + x^2 never gives -10: this row fails, the others do not.
    let mut params = DistortionParams::new(Stage::Prior, 2);
    params.axes[0] = Some(base().with("TPD.FWD.4", 1.0));
    let distortion = Distortion::new(&params).unwrap();
    let raw = distortion
        .undistort(&[6.0, 1.0, -10.0, 1.0, f64::NAN, 1.0])
        .unwrap();
    assert_eq!(common::bits(raw.status()), [0, 3, 1]);
    assert!((raw.values()[0] - 2.0).abs() < 1e-9 && raw.values()[1] == 1.0);
    assert!(raw.values()[2..].iter().all(|value| value.is_nan()));

    // The same inside a linear transformation.
    let linear = Linear::new(&[0.0, 0.0], &[1.0, 0.0, 0.0, 1.0], &[1.0, 1.0])
        .unwrap()
        .with_distortion(distortion.clone())
        .unwrap();
    let pixels = linear
        .intermediate_to_pixel(&[6.0, 1.0, -10.0, 1.0, 12.0, 1.0], FITS)
        .unwrap();
    assert_eq!(common::bits(pixels.status()), [0, 3, 0]);
    assert!(pixels.values()[2].is_nan() && (pixels.values()[4] - 3.0).abs() < 1e-9);

    for domain in [
        &[Domain::new(0.0, 1e6); 2][..],
        &[Domain::new(5.0, 1.0); 2],
        &[Domain::new(0.0, 1.0)],
    ] {
        assert!(matches!(
            distortion.statistics(domain),
            Err(Error::InvalidArgument { .. })
        ));
    }
    // One sample of x^2, at the start of the range.
    let one = [Domain::new(3.0, 8.0).sampled(Sampling::Points(1)); 2];
    let statistics = distortion.statistics(&one).unwrap();
    assert_eq!((statistics.samples, statistics.axes[0].max), (1, 9.0));
}

/// `status` 0 means that the result is right, also where there is none.
#[test]
fn inversions_without_a_solution_are_flagged() {
    // x + sqrt(x): no value for negative x, and never negative.
    let mut params = DistortionParams::new(Stage::Prior, 2);
    params.axes[0] = Some(
        AxisDistortion::new(DistortionKind::GeneralPolynomial)
            .with("NAXES", 2)
            .with("NTERMS", 1)
            .with("TERM.1.VAR.1", 0.5),
    );
    let distortion = Distortion::new(&params).unwrap();
    let distorted = distortion.distort(&[-1.0, 1.0, 4.0, 1.0]).unwrap();
    assert!(!distorted.status()[0].is_valid());
    assert_eq!(distorted.get(1), Some(Ok(&[6.0, 1.0][..])));
    let original = distortion.undistort(&[-3.0, 1.0, 6.0, 1.0]).unwrap();
    assert_eq!(common::invalid(original.status()), [1, 0]);
    assert!((original.values()[2] - 4.0).abs() < 1e-9);

    // SIP with a strong distortion, far outside the image.
    let sip = "A_2_0   = 1.0E-4\nA_1_1   = -5.0E-5\nA_0_2   = 3.0E-5\n\
               B_0_2   = 8.0E-5\nB_1_1   = 5.0E-5\n";
    let wcs = tangent("TAN", sip).unwrap();
    let sky: Vec<f64> = (-20..=20)
        .flat_map(|x| (-20..=20).flat_map(move |y| [150.0 + f64::from(x), -30.0 + f64::from(y)]))
        .collect();
    let pixels = wcs.world_to_pixel(&sky, FITS).unwrap();
    let back = wcs.pixel_to_world(pixels.values(), FITS).unwrap();
    let mut valid = 0;
    for (row, status) in pixels.status().iter().enumerate() {
        if status.is_valid() {
            valid += 1;
            assert!((back.values()[2 * row + 1] - sky[2 * row + 1]).abs() < 1e-9);
        }
    }
    assert!(valid > 100 && valid < pixels.len(), "{valid}");
}

#[test]
fn one_sample_uses_only_the_start_of_the_axis() -> Result<(), Error> {
    // A sequent correction of x^2 / 1024 pixels, with an identity matrix.
    let mut params = DistortionParams::new(Stage::Sequent, 2);
    params.axes[0] = Some(
        AxisDistortion::new(DistortionKind::Tpd)
            .with("NAXES", 2)
            .with("TPD.FWD.4", 1.0 / 1024.0),
    );
    let linear = Linear::new(&[0.0; 2], &[1.0, 0.0, 0.0, 1.0], &[1.0; 2])?
        .with_distortion(Distortion::new(&params)?)?;
    let range = Domain::new(3.0, 8.0);
    let one = range.sampled(Sampling::Points(1));
    for (domain, samples, last_x) in [
        ([one, one], 1, 3.0),
        ([one, range], 6, 3.0),
        ([range, one], 6, 8.0),
    ] {
        let stats = linear.distortion_statistics(&domain, FITS)?;
        assert_eq!(stats.samples, samples);
        assert_eq!(stats.total.max, last_x * last_x / 1024.0);
    }
    Ok(())
}

#[test]
fn statistics_use_the_pixel_origin() {
    let wcs = tangent("TAN", "A_2_0   = 1.0E-3\nB_0_2   = 1.0E-9\n").unwrap();
    let largest = |start: f64, origin| {
        let domain = [Domain::new(start, start + 10.0); 2];
        wcs.distortion_statistics(&domain, origin).unwrap().axes[0].max
    };
    // The largest offset from CRPIX1 = 50 is at the first pixel.
    assert!((largest(0.0, PixelOrigin::ZeroBased) - 1e-3 * 49.0 * 49.0).abs() < 1e-12);
    assert!((largest(0.0, FITS) - 1e-3 * 50.0 * 50.0).abs() < 1e-12);
    // Beyond CRPIX1 it is at the last one.
    assert!((largest(60.0, PixelOrigin::ZeroBased) - 1e-3 * 21.0 * 21.0).abs() < 1e-12);
}

/// A prior and a sequent distortion on the last of several representations,
/// with gaps in the letters before it.
#[test]
fn alternates_with_gaps_keep_their_distortions() {
    for keys in [" ", "B", "Z", " B", "BD", " CZ", " ABC"] {
        let last = keys.chars().last().unwrap();
        let mut header = String::from("NAXIS   = 2\n");
        for key in keys.chars() {
            header += &format!(
                "CTYPE1{key} = 'RA---TAN'\nCTYPE2{key} = 'DEC--TAN'\n\
                 CDELT1{key} = -0.01\nCDELT2{key} = 0.01\n"
            );
        }
        for stage in ["P", "Q"] {
            header += &format!(
                "C{stage}DIS1{last} = 'TPD'\nD{stage}1{last}    = 'NAXES: 2'\n\
                 D{stage}1{last}    = 'TPD.FWD.4: 1E-3'\n"
            );
        }
        header += &format!("DVERR{last}  = 1.5\n");
        let header = cards(&header);
        let header = WcsHeader::parse_cards(&header, &ParseOptions::default()).unwrap();
        for key in keys.chars() {
            let wcs = header.wcs(key).unwrap();
            let found = [wcs.prior_distortion(), wcs.sequent_distortion()]
                .map(|params| params.map(|params| params.max_correction));
            let expected = (key == last).then_some(1.5);
            assert_eq!(found, [expected; 2], "{keys:?} {key:?}");
        }
    }
}

/// A plate solution keeps its two polynomials when the axes change places.
#[test]
fn swapped_axes_keep_every_distortion() {
    for file in [
        "DSS.keyrec",
        "TNX.keyrec",
        "ZPX.keyrec",
        "TPV7.keyrec",
        "SIPTPV.keyrec",
    ] {
        let wcs = wcs(file, ' ');
        let (swapped, _) = wcs
            .select_axes(&[AxisSelector::Axis(1), AxisSelector::Axis(0)])
            .unwrap();
        let pixels = grid([400, 400], 10);
        let swap = |coords: &[f64]| -> Vec<f64> {
            coords.chunks(2).flat_map(|row| [row[1], row[0]]).collect()
        };
        let expected = wcs.pixel_to_world(&pixels, FITS).unwrap();
        let actual = swapped.pixel_to_world(&swap(&pixels), FITS).unwrap();
        for (actual, expected) in swap(actual.values()).iter().zip(expected.values()) {
            assert!(
                (actual - expected).abs() < 1e-11,
                "{file}: {actual} {expected}"
            );
        }
    }
}

/// A tangential image with either order of the axes.
fn oriented(latitude_first: bool, code: &str, more: &[&str]) -> Wcs {
    let (ctype, crval) = if latitude_first {
        (["DEC-", "RA--"], [-30.0, 150.0])
    } else {
        (["RA--", "DEC-"], [150.0, -30.0])
    };
    let mut cards = vec![
        format!("CTYPE1  = '{}-{code}'", ctype[0]),
        format!("CTYPE2  = '{}-{code}'", ctype[1]),
        format!("CRVAL1  = {:.1}", crval[0]),
        format!("CRVAL2  = {:.1}", crval[1]),
    ];
    let linear = ["CRPIX1  = 50.0", "CRPIX2  = 50.0", "CD1_1   = -0.01"];
    let all = linear.iter().chain(&["CD2_2   = 0.01"]).chain(more);
    cards.extend(all.map(|&card| card.to_owned()));
    let cards: Vec<_> = cards
        .iter()
        .map(|text| {
            let mut card = [b' '; 80];
            card[..text.len()].copy_from_slice(text.as_bytes());
            card
        })
        .collect();
    Wcs::from_header_cards(&cards).unwrap()
}

fn names(cards: &[[u8; 80]], keyword: &str) -> bool {
    cards
        .iter()
        .any(|card| card.starts_with(keyword.as_bytes()))
}

#[test]
fn written_headers_keep_the_distortion() {
    let general_tpv = [
        "CQDIS1  = 'TPV'",
        "DQ1     = 'NAXES: 2'",
        "DQ1     = 'TPV.0: 0.1'",
        "DQ1     = 'TPV.4: 0.5'",
        "CQDIS2  = 'TPV'",
        "DQ2     = 'NAXES: 2'",
        "DQ2     = 'AXIS.1: 2'",
        "DQ2     = 'AXIS.2: 1'",
        "DQ2     = 'TPV.1: 1.0'",
    ];
    let sip = ["A_2_0   = 1.0E-3", "B_2_0   = 1.0E-3"];
    let both = ["PV1_4   = 0.1", sip[0], sip[1]];
    for (latitude_first, code, more, native) in [
        (false, "TAN", &sip[..], "A_2_0"),
        (false, "TPV", &both[..1], "PV1_4"),
        // A missing TPV.1 is zero, a missing PV1_1 is one.
        (false, "TAN", &general_tpv[..], "PV1_1"),
        (false, "TPU", &both[..1], "CPDIS1"),
        (false, "TPV", &both[..], "CPDIS1"),
        (true, "TPV", &both[..], "CPDIS1"),
    ] {
        let mut wcs = oriented(latitude_first, code, more);
        let pixel = [20.0, 30.0];
        let expected = wcs.pixel_to_world(&pixel, FITS).unwrap();
        let cards = wcs.to_header().unwrap();
        assert!(names(&cards, native), "{code} {native}");
        wcs.write_distortion_as_tpd().unwrap();
        let translated = wcs.to_header().unwrap();
        assert!(!names(&translated, "A_2_0") && !names(&translated, "PV1_"));
        assert!(names(&translated, "CPDIS1") || names(&translated, "CQDIS1"));
        for cards in [cards, translated] {
            let again = Wcs::from_header_cards(&cards).unwrap();
            let actual = again.pixel_to_world(&pixel, FITS).unwrap();
            for (actual, expected) in actual.values().iter().zip(expected.values()) {
                assert!((actual - expected).abs() < 1e-12, "{code} {native}");
            }
        }
    }
}

/// The cards of a WCSLIB sample header with its `WATi_nnn` strings in new
/// pieces, which `divide` makes of each complete string.
fn with_wat(file: &str, divide: impl Fn(&str) -> Vec<String>) -> Vec<[u8; 80]> {
    let text = |card: &[u8; 80]| String::from_utf8(card.to_vec()).unwrap();
    let (wat, mut header): (Vec<_>, Vec<_>) = keyrec_cards(file)
        .into_iter()
        .filter(|card| !card.starts_with(b"END"))
        .partition(|card| card.starts_with(b"WAT1_") || card.starts_with(b"WAT2_"));
    for axis in ["WAT1_", "WAT2_"] {
        let string: String = wat
            .iter()
            .map(text)
            .filter(|card| card.starts_with(axis))
            .map(|card| format!("{:68}", card[11..].split('\'').next().unwrap()))
            .collect();
        for (index, piece) in divide(string.trim_end()).iter().enumerate() {
            header.extend(cards(&format!("{axis}{:03}= '{piece}'", index + 1)));
        }
    }
    header
}

/// Divide a string after at most `width` characters.
fn pieces(string: &str, width: usize) -> Vec<String> {
    let bytes = string.as_bytes().chunks(width);
    bytes
        .map(|piece| String::from_utf8(piece.to_vec()).unwrap())
        .collect()
}

/// Divide a string at blanks, which are lost, as by a program that trims.
fn pieces_at_blanks(string: &str, width: usize) -> Vec<String> {
    let mut pieces = vec![String::new()];
    for word in string.split(' ') {
        let last = pieces.last_mut().unwrap();
        if last.is_empty() {
            *last = word.to_owned();
        } else if last.len() + 1 + word.len() <= width {
            *last += " ";
            *last += word;
        } else {
            pieces.push(word.to_owned());
        }
    }
    pieces
}

/// World coordinates of the pixels (1, 1), (400, 1) and (200, 400) from
/// Astropy 8.0.3, `WCS(header).all_pix2world(pixels, 1)`, for the original
/// cards.
const ASTROPY_WAT: [(&str, [f64; 6]); 2] = [
    (
        "TNX.keyrec",
        [
            266.713_922_443_598,
            -30.148_961_674_446,
            266.713_906_146_747,
            -30.119_039_064_803,
            266.748_503_959_364,
            -30.134_038_450_248,
        ],
    ),
    (
        "ZPX.keyrec",
        [
            321.056_617_361_503,
            37.205_397_421_576,
            321.057_144_384_053,
            37.177_418_831_934,
            321.021_738_700_106,
            37.192_079_594_075,
        ],
    ),
];

fn assert_astropy(header: &[[u8; 80]], expected: &[f64; 6], name: &str) {
    let wcs = Wcs::from_header_cards(header).unwrap_or_else(|error| panic!("{name}: {error}"));
    let world = wcs
        .pixel_to_world(&[1.0, 1.0, 400.0, 1.0, 200.0, 400.0], FITS)
        .unwrap();
    for (actual, expected) in world.values().iter().zip(expected) {
        assert!(
            (actual - expected).abs() < 1e-10,
            "{name}: {actual} {expected}"
        );
    }
}

#[test]
fn wat_strings_in_full_cards_agree_with_astropy() {
    for (file, expected) in &ASTROPY_WAT {
        assert_astropy(&keyrec_cards(file), expected, file);
        assert_astropy(&with_wat(file, |string| pieces(string, 68)), expected, file);
    }
}

#[test]
fn wat_strings_give_the_same_or_are_refused() {
    for (file, expected) in &ASTROPY_WAT {
        // Short cards, divided at blanks, and several blanks in a row.
        for width in 32..=68 {
            let header = with_wat(file, |string| pieces_at_blanks(string, width));
            assert_astropy(&header, expected, &format!("{file} {width}"));
        }
        let header = with_wat(file, |string| pieces(&string.replace(' ', "  "), 68));
        assert_astropy(&header, expected, file);

        // Divided within a word or number, or with a card left out.
        let mut damaged: Vec<_> = (30..68)
            .map(|width| with_wat(file, |string| pieces(string, width)))
            .collect();
        for card in 1..=5 {
            for axis in 1..=2 {
                let missing = format!("WAT{axis}_{card:03}");
                let mut header = with_wat(file, |string| pieces(string, 68));
                header.retain(|card| !card.starts_with(missing.as_bytes()));
                damaged.push(header);
            }
        }
        for (index, header) in damaged.iter().enumerate() {
            let result = Wcs::from_header_cards(header);
            assert!(result.is_err(), "{file} {index}: {result:?}");
        }
    }
}

#[test]
fn wat_strings_of_an_unknown_polynomial_are_refused() {
    for kind in [0, 4, 11, 33] {
        let header = with_wat("TNX.keyrec", |string| {
            let changed = string.replacen("\"1. ", &format!("\"{kind}. "), 1);
            assert_ne!(changed, string);
            // A short last card, which gets blanks at its end.
            pieces_at_blanks(&changed, 60)
        });
        let result = Wcs::from_header_cards(&header);
        assert!(result.is_err(), "{kind}: {result:?}");
    }
}

/// TPV of a pixel list and of an image array in a binary table.
#[test]
fn tpv_in_a_table_is_written_with_its_keywords() {
    let list = "TCTYP11 = 'RA---TPV'\nTCTYP12 = 'DEC--TPV'\nTCRVL11 = 150.0\nTCRVL12 = -30.0\n\
                TCRPX11 = 50.0\nTCRPX12 = 50.0\nTCDLT11 = -0.01\nTCDLT12 = 0.01\n";
    let array = "WCAX5   = 2\n1CTYP5  = 'RA---TPV'\n2CTYP5  = 'DEC--TPV'\n1CRVL5  = 150.0\n\
                 2CRVL5  = -30.0\n1CRPX5  = 50.0\n2CRPX5  = 50.0\n1CDLT5  = -0.01\n2CDLT5  = 0.01\n";
    for (header, parameters, keyword) in [
        (list, "", "TV11_1"),
        (list, "TV11_4  = 0.1\nTV12_10 = 0.2\n", "TV12_10"),
        (array, "", "1V5_1"),
        (array, "1V5_4   = 0.1\n2V5_10  = 0.2\n", "2V5_10"),
    ] {
        let read = |cards: &[[u8; 80]]| {
            let header = WcsHeader::parse_table_cards(cards, &ParseOptions::standard()).unwrap();
            assert_eq!(header.representations().len(), 1, "{keyword}");
            let (_, params) = header.iter().next().unwrap();
            params.unwrap().into_wcs().unwrap()
        };
        let wcs = read(&cards(&format!("{header}{parameters}")));
        let written = wcs.to_header().unwrap();
        assert!(names(&written, keyword), "{keyword}");
        assert!(!names(&written, "PV"), "{keyword}");
        let again = read(&written);
        let world = |wcs: &Wcs| wcs.pixel_to_world(&[10.0, 80.0], FITS).unwrap();
        assert_near(
            world(&again).values().try_into().unwrap(),
            world(&wcs).values().try_into().unwrap(),
        );
    }
}

/// SIP has two axes, also if the header names one only.
#[test]
fn sip_provides_the_second_axis() {
    let one =
        "CTYPE1  = 'LINEAR'\nCRPIX1  = 5.0\nCDELT1  = 2.0\nA_2_0   = 1.0E-3\nA_0_2   = 1.0E-4\n";
    let read = |text: String| Wcs::from_header_cards(&cards(&text)).unwrap();
    let short = read(format!("NAXIS   = 1\n{one}"));
    let complete = read(format!(
        "NAXIS   = 2\n{one}CRPIX2  = 0.0\nCRVAL2  = 0.0\nCDELT2  = 1.0\n"
    ));
    let pixels = [15.0, 20.0];
    let world = short.pixel_to_world(&pixels, FITS).unwrap();
    assert_eq!(world, complete.pixel_to_world(&pixels, FITS).unwrap());
    // 2 (10 + 0.001 * 10^2 + 0.0001 * 20^2)
    assert!((world.values()[0] - 20.28).abs() < 1e-12);
    assert_eq!(world.values()[1], 20.0);
}

/// Parameters in column 100: written if the keyword has at most eight
/// characters, an error if not, because FITS has no other form for it.
#[test]
fn table_keywords_are_never_cut() {
    for (key, index, in_array, in_list) in [
        (' ', 10, Ok("1V100_10"), Ok("TV100_10")),
        ('A', 9, Ok("1V100_9A"), Ok("TV100_9A")),
        ('A', 10, Err("1V100_10A"), Err("TV100_10A")),
    ] {
        let image = Wcs::from_header_cards(&cards(&format!(
            "CTYPE1  = 'RA---TPV'\nCTYPE2  = 'DEC--TPV'\nCDELT1  = -0.01\nCDELT2  = 0.01\n\
             {:<8}= 0.005\n",
            format!("PV1_{index}")
        )))
        .unwrap();
        let world = |wcs: &Wcs| wcs.pixel_to_world(&[40.0, 80.0], FITS).unwrap();
        for (is_list, expected) in [(false, in_array), (true, in_list)] {
            let mut params = image.to_params().unwrap();
            params.set_alternate(key).unwrap();
            if is_list {
                params
                    .set_pixel_list_columns(&[Some(100), Some(101)])
                    .unwrap();
            } else {
                params.set_image_array_column(Some(100)).unwrap();
            }
            let wcs = params.into_wcs().unwrap();
            match (wcs.to_header(), expected) {
                (Ok(written), Ok(keyword)) => {
                    assert!(names(&written, keyword), "{keyword}");
                    let header =
                        WcsHeader::parse_table_cards(&written, &ParseOptions::standard()).unwrap();
                    assert_eq!(header.representations().len(), 1, "{keyword}");
                    let (_, params) = header.iter().next().unwrap();
                    let again = params.unwrap().into_wcs().unwrap();
                    assert_near(
                        world(&again).values().try_into().unwrap(),
                        world(&wcs).values().try_into().unwrap(),
                    );
                }
                // The error has the message of WCSLIB.
                (Err(Error::Library(error)), Err(keyword)) => {
                    assert_eq!(error.function, "wcshdo");
                    assert_eq!(error.kind, ErrorKind::InvalidParameter);
                    assert!(error.message.contains(keyword), "{error}");
                }
                (result, expected) => panic!("{result:?}, expected {expected:?}"),
            }
        }
    }
}

/// Only the sign card of a DSS header tells a southern plate. The solution is
/// a plate scale without further terms, so the plate center and a pixel on its
/// meridian follow from the cards.
#[test]
fn dss_plate_center_has_the_sign_of_its_card() {
    let scale = 67.2_f64; // arcsec per mm
    let size = 15.0_f64; // microns per pixel
    let (corner, center) = ([6498.0, 19120.0], 177_500.0);
    for (sign, factor) in [("'-'", -1.0), ("'-       '", -1.0), ("'+'", 1.0)] {
        let wcs = Wcs::from_header_cards(&cards(&format!(
            "NAXIS   = 2\nCNPIX1  = {:.1}\nCNPIX2  = {:.1}\nPPO3    = {center:.1}\nPPO6    = {center:.1}\n\
             XPIXELSZ= {size:.1}\nYPIXELSZ= {size:.1}\n\
             PLTRAH  = 5\nPLTRAM  = 22\nPLTRAS  = 16.12\n\
             PLTDECSN= {sign}\nPLTDECD = 14\nPLTDECM = 57\nPLTDECS = 10.8\n\
             AMDX1   = {scale}\nAMDX2   = 0.0\nAMDX3   = 0.0\n\
             AMDY1   = {scale}\nAMDY2   = 0.0\nAMDY3   = 0.0\n",
            corner[0], corner[1]
        )))
        .unwrap();
        let longitude = 15.0 * (5.0 + 22.0 / 60.0 + 16.12 / 3600.0);
        let latitude = factor * (14.0 + 57.0 / 60.0 + 10.8 / 3600.0);

        // The corner keywords count from the edge of a pixel, FITS from its center.
        let [x, y] = corner.map(|corner| center / size - corner + 0.5);
        let world = wcs.pixel_to_world(&[x, y, x, y + 1000.0], FITS).unwrap();
        let north = (1000.0 * size / 1000.0 * scale / 3600.0).to_radians();
        let expected = [
            longitude,
            latitude,
            longitude,
            latitude + north.atan().to_degrees(),
        ];
        for (actual, expected) in world.values().iter().zip(expected) {
            assert!(
                (actual - expected).abs() < 1e-10,
                "{sign}: {actual} {expected}"
            );
        }
    }
}

/// `WATi_nnn` of a type without distortion leave the one of `CQDISi` alone.
#[test]
fn wat_strings_without_a_distortion_keep_the_others() {
    // x + 0.1 x^2 y, in degrees.
    let polynomial = "CQDIS1  = 'Polynomial'\nDQ1     = 'NAXES: 2'\nDQ1     = 'AXIS.1: 1'\n\
                      DQ1     = 'AXIS.2: 2'\nDQ1     = 'NTERMS: 1'\nDQ1     = 'TERM.1.COEFF: 0.1'\n\
                      DQ1     = 'TERM.1.VAR.1: 2'\nDQ1     = 'TERM.1.VAR.2: 1'\n";
    // On x in pixels: x + 0.001 x^2.
    let sip = "A_2_0   = 1.0E-3\n";
    let corrected = |x: f64, y: f64| [x + 0.1 * x * x * y, y];
    for wat in [
        "",
        "WAT1_001= 'wtype=tan axtype=ra'\nWAT2_001= 'wtype=tan axtype=dec'\n",
        "WAT1_001= 'wtype=linear'\n",
    ] {
        let wcs = tangent("TAN", &format!("{polynomial}{wat}")).unwrap();
        assert_near(intermediate(&wcs, [1.0, 20.0]), corrected(0.49, -0.3));

        let wcs = tangent("TAN", &format!("{sip}{polynomial}{wat}")).unwrap();
        let x = -0.01 * (-49.0 + 1e-3 * 49.0 * 49.0);
        assert_near(intermediate(&wcs, [1.0, 20.0]), corrected(x, -0.3));
    }
}
