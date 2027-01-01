//! N-axis transforms and construction from parameters.

mod common;

use common::cards;
use wcslib_rust::error::{ErrorKind, LibraryError, Unsupported};
use wcslib_rust::keywords::{MatrixForm, PsCard, PvCard};
use wcslib_rust::{CelestialWcs, Error, PixelOrigin, Status, Wcs, WcsParams};

const FITS: PixelOrigin = PixelOrigin::OneBased;
const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

const SKY: &str = "\
CTYPE1  = 'RA---SIN'
CTYPE2  = 'DEC--SIN'
CRPIX1  = 128.5
CRPIX2  = 64.0
CRVAL1  = 83.0
CRVAL2  = 22.0
CDELT1  = -0.025
CDELT2  = 0.025
PC1_1   = 0.8
PC1_2   = -0.6
PC2_1   = 0.6
PC2_2   = 0.8
";
const FREQUENCY: &str = "\
CTYPE3  = 'FREQ'
CUNIT3  = 'MHz'
CRPIX3  = 3.0
CRVAL3  = 1420.0
CDELT3  = 0.5
";
const STOKES: &str = "\
CTYPE4  = 'STOKES'
CRPIX4  = 1.0
CRVAL4  = 1.0
CDELT4  = 1.0
";

fn assert_near(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= tolerance, "expected {e}, got {a}");
    }
}

#[test]
fn cube_and_stokes_axes_agree_with_the_image_and_linear_axes() {
    let image = CelestialWcs::from_header_cards(&cards(SKY)).unwrap();
    let sky_pixels: Vec<[f64; 2]> = (0..700)
        .map(|i| [f64::from(i % 29) * 9.0, f64::from(i / 29) * 5.0])
        .collect();
    let sky = image.pixel_to_world(&sky_pixels, ZERO).unwrap();

    for (header, naxis) in [
        (format!("{SKY}{FREQUENCY}"), 3),
        (format!("{SKY}{FREQUENCY}{STOKES}"), 4),
    ] {
        let wcs = Wcs::from_header_bytes(cards(&header).as_flattened()).unwrap();
        assert_eq!(wcs.naxis(), naxis);
        assert_eq!(wcs.longitude_axis(), Some(0));
        assert_eq!(wcs.latitude_axis(), Some(1));
        assert_eq!(wcs.spectral_axis(), Some(2));
        let codes: Vec<i32> = wcs.axes().iter().map(|axis| axis.code).collect();
        assert_eq!(codes[..3], [2200, 2201, 3000]);
        assert_eq!(wcs.cunit()[..3], ["deg", "deg", "Hz"]);
        assert_eq!(wcs.lonpole(), Some(180.0));

        // Channel k is at 1420 MHz + (k - 2) * 0.5 MHz, Stokes plane s is s + 1.
        let mut pixels = Vec::new();
        let mut expected = Vec::new();
        for (i, (pixel, world)) in (0_u8..=255).cycle().zip(sky_pixels.iter().zip(sky.rows())) {
            let channel = f64::from(i);
            let plane = f64::from(i % 4);
            let [lon, lat] = world.unwrap();
            pixels.extend(&[pixel[0], pixel[1], channel, plane][..naxis]);
            expected.extend(&[lon, lat, 1.42e9 + (channel - 2.0) * 5e5, plane + 1.0][..naxis]);
        }
        let world = wcs.pixel_to_world(&pixels, ZERO).unwrap();
        assert!(world.all_valid());
        for (row, expected) in world.values().chunks(naxis).zip(expected.chunks(naxis)) {
            assert_near(&row[..2], &expected[..2], 1e-12);
            assert_near(&row[2..], &expected[2..], 1e-6);
        }
        let back = wcs.world_to_pixel(world.values(), ZERO).unwrap();
        assert!(back.all_valid());
        assert_near(back.values(), &pixels, 1e-9);
    }
}

#[test]
fn invalid_rows_hold_nan_and_keep_their_place() {
    let wcs = Wcs::from_header_cards(&cards(&format!("{SKY}{FREQUENCY}"))).unwrap();
    let good = [128.5, 64.0, 3.0];
    // Rows in three chunks of the largest scratch size. Outside the sphere
    // both sky axes are invalid, NaN flags only its own axis.
    let mut pixels: Vec<f64> = good.repeat(1500);
    let outside = [0, 683, 1499];
    let not_a_number = [1, 2, 700, 1498];
    for row in outside {
        pixels[row * 3] = 1e5;
    }
    for row in not_a_number {
        pixels[row * 3 + 2] = f64::NAN;
    }
    let steps = wcs.pixel_to_world_steps(&pixels, FITS).unwrap();
    for (row, &status) in steps.status().iter().enumerate() {
        let coords = &steps.values()[row * 3..][..3];
        let values = [
            steps.native()[row][0],
            steps.native()[row][1],
            steps.intermediate()[row * 3],
        ];
        let expected = if outside.contains(&row) {
            0b011
        } else if not_a_number.contains(&row) {
            0b100
        } else {
            0
        };
        assert_eq!(status.bits(), expected, "row {row}");
        if expected == 0 {
            assert_near(coords, &[83.0, 22.0, 1.42e9], 1e-6);
            assert_near(&values[1..], &[90.0, 0.0], 1e-10);
        } else {
            assert!(coords.iter().chain(&values).all(|value| value.is_nan()));
        }
    }

    // The inverse goes through the same native coordinates.
    let forward = wcs.pixel_to_world_steps(&[140.0, 50.0, 3.0], FITS).unwrap();
    let inverse = wcs.world_to_pixel_steps(forward.values(), FITS).unwrap();
    assert_near(inverse.values(), &[140.0, 50.0, 3.0], 1e-9);
    assert_near(inverse.intermediate(), forward.intermediate(), 1e-6);
    assert_near(
        inverse.native().as_flattened(),
        forward.native().as_flattened(),
        1e-9,
    );
    assert!(forward.native()[0][1] < 89.9);

    let (mut world, mut status) = ([0.0; 6], [Status::VALID; 2]);
    wcs.pixel_to_world_into(&pixels[..6], FITS, &mut world, &mut status)
        .unwrap();
    assert_eq!(common::bits(&status), [0b011, 0b100]);
    assert!(world.iter().all(|value| value.is_nan()));
    assert!(matches!(
        wcs.pixel_to_world_into(&pixels[..6], FITS, &mut world, &mut status[..1]),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        wcs.pixel_to_world(&pixels[..4], FITS),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(wcs.pixel_to_world(&[], FITS).unwrap().is_empty());
}

/// Rows after an invalid one get their own values of every step.
#[test]
fn steps_stay_with_their_rows() {
    let wcs = Wcs::from_header_cards(&cards(&format!("{SKY}{FREQUENCY}"))).unwrap();
    let rows = [
        [100.0, 50.0, 1.0],
        [f64::NAN, 50.0, 1.0],
        [140.0, 70.0, 5.0],
        [1e5, 50.0, 1.0],
        [150.0, 20.0, 9.0],
    ];
    let pixels = rows.as_flattened();
    let all = wcs.pixel_to_world_steps(pixels, FITS).unwrap();
    assert_eq!(common::bits(all.status()), [0, 0b001, 0, 0b011, 0]);
    let back = wcs.world_to_pixel_steps(all.values(), FITS).unwrap();
    for (index, row) in rows.iter().enumerate() {
        let values = index * 3..index * 3 + 3;
        if !all.status()[index].is_valid() {
            assert!(all.intermediate()[values].iter().all(|x| x.is_nan()));
            continue;
        }
        let one = wcs.pixel_to_world_steps(row, FITS).unwrap();
        assert_near(&all.values()[values.clone()], one.values(), 0.0);
        assert_near(&all.intermediate()[values.clone()], one.intermediate(), 0.0);
        assert_eq!(all.native()[index], one.native()[0]);
        let one = wcs.world_to_pixel_steps(one.values(), FITS).unwrap();
        assert_near(&back.values()[values.clone()], one.values(), 0.0);
        assert_near(&back.intermediate()[values], one.intermediate(), 0.0);
        assert_eq!(back.native()[index], one.native()[0]);
    }
}

/// An error of an earlier setup does not become the cause of a later one.
#[test]
fn a_second_setup_has_its_own_cause() {
    let mut params = WcsParams::new(3).unwrap();
    params.set_ctype(&["RA---TAN", "DEC--TAN", "FREQ"]).unwrap();
    let wcs = params.into_wcs().unwrap();
    // The record of this failure stays in the projection.
    assert!(
        !wcs.pixel_to_world(&[1.0, 1.0, 1.0], FITS)
            .unwrap()
            .is_empty()
    );
    assert!(
        !wcs.world_to_pixel(&[180.0, 0.0, 1.0], FITS)
            .unwrap()
            .all_valid()
    );
    // The unit Hz of the first setup does not fit a velocity.
    let mut params = wcs.into_params();
    params
        .set_ctype(&["RA---TAN", "DEC--TAN", "VOPT-F2W"])
        .unwrap();
    let error = params.into_wcs().unwrap_err().to_string();
    assert!(error.contains("CUNIT3"), "{error}");
}

#[test]
fn parameters_and_header_describe_the_same_wcs() {
    let base = || {
        let mut params = WcsParams::new(2).unwrap();
        params.set_ctype(&["RA---SIN", "DEC--SIN"]).unwrap();
        params.set_crpix(&[128.5, 64.0]).unwrap();
        params.set_crval(&[83.0, 22.0]).unwrap();
        params.set_cdelt(&[-0.025, 0.025]).unwrap();
        params
    };
    let mut pc = base();
    pc.set_pc(&[0.8, -0.6, 0.6, 0.8]).unwrap();
    let mut cd = base();
    cd.set_cd(&[-0.02, 0.015, 0.015, 0.02]).unwrap();
    let mut crota = base();
    crota
        .set_crota(&[0.0, (-0.6_f64).atan2(0.8).to_degrees()])
        .unwrap();

    let pixels = [1.0, 1.0, 200.0, 17.0, 64.0, 250.0];
    let header = Wcs::from_header_cards(&cards(SKY)).unwrap();
    let expected = header.pixel_to_world(&pixels, FITS).unwrap();
    for (params, form) in [
        (pc, MatrixForm::Pc),
        (cd, MatrixForm::Cd),
        (crota, MatrixForm::Crota),
    ] {
        assert_eq!(params.matrix_form(), form);
        let wcs = params.into_wcs().unwrap();
        // A copy repeats the setup and must not change the result.
        for wcs in [wcs.clone(), wcs] {
            let world = wcs.pixel_to_world(&pixels, FITS).unwrap();
            assert_eq!(common::bits(world.status()), [0; 3]);
            assert_near(world.values(), expected.values(), 1e-12);
        }
    }

    for mut moved in [header.to_params().unwrap(), header.into_params()] {
        moved.set_crval(&[10.0, 22.0]).unwrap();
        let world = moved
            .into_wcs()
            .unwrap()
            .pixel_to_world(&pixels, FITS)
            .unwrap();
        for (row, original) in world.values().chunks(2).zip(expected.values().chunks(2)) {
            assert_near(row, &[original[0] - 73.0, original[1]], 1e-12);
        }
    }
}

/// The part of WCSLIB that failed knows the cause.
#[test]
fn failed_setup_reports_the_innermost_cause() {
    let setup = |ctype: &[&str], crval: &[f64]| {
        let mut params = WcsParams::new(ctype.len()).unwrap();
        params.set_ctype(ctype).unwrap();
        params.set_crval(crval).unwrap();
        params.into_wcs().unwrap_err().to_string()
    };
    for (error, cause) in [
        (setup(&["VOPT-F2W"], &[1e6]), "Missing required rest"),
        (
            setup(&["RA---COP", "DEC--COP"], &[0.0; 2]),
            "conic perspective",
        ),
        (setup(&["MASS-LOG"], &[-1.0]), "needs a positive CRVAL"),
        (setup(&["MASS-LOG"], &[0.0]), "needs a positive CRVAL"),
        // A projection is for both axes, on which the crate relies.
        (setup(&["RA---TAN", "DEC"], &[0.0; 2]), "celestial axes"),
        (setup(&["RA", "DEC--TAN"], &[0.0; 2]), "celestial axes"),
    ] {
        assert!(error.contains(cause), "{error}");
    }
    let header = "NAXIS   = 1\nCTYPE1  = 'X'\nCQDIS1  = 'Polynomial'\nDQ1     = 'NAXES: 1'\n\
                  DQ1     = 'NTERMS: 0'";
    let error = Wcs::from_header_cards(&cards(header)).unwrap_err();
    assert!(error.to_string().contains("number of terms"), "{error}");
}

#[test]
fn failed_setup_reports_the_message_of_wcslib() {
    let mut unknown = WcsParams::new(2).unwrap();
    unknown.set_ctype(&["RA---FOO", "DEC--BAR"]).unwrap();
    let Err(Error::Library(error)) = unknown.into_wcs() else {
        panic!("an unknown projection must fail");
    };
    assert_eq!(
        (error.function, error.kind, error.status),
        ("wcsset", ErrorKind::InconsistentAxisTypes, 4)
    );
    // The text that twcs.c expects.
    assert_eq!(
        error.message,
        "Unrecognized projection code (FOO in CTYPE1)"
    );

    let mut singular = WcsParams::new(2).unwrap();
    singular.set_pc(&[1.0, 1.0, 0.0, 0.0]).unwrap();
    let Err(Error::Library(error)) = singular.into_wcs() else {
        panic!("a singular matrix must fail");
    };
    assert_eq!(error.kind, ErrorKind::SingularMatrix);
    assert!(error.message.contains("singular"), "{}", error.message);
}

#[test]
fn setters_refuse_values_that_wcslib_does_not_check() {
    let mut params = WcsParams::new(2).unwrap();
    let pv = |axis, index| PvCard {
        fits_axis: axis,
        index,
        value: 0.0,
    };
    let ps = |axis, index| PsCard {
        fits_axis: axis,
        index,
        value: "name".to_owned(),
    };
    params.set_pv(&[pv(0, 1), pv(2, 99)]).unwrap();
    params.set_ps(&[ps(1, 0), ps(2, 99)]).unwrap();
    for (axis, index) in [(3, 1), (usize::MAX, 1), (1, 100), (1, usize::MAX)] {
        assert!(params.set_pv(&[pv(axis, index)]).is_err());
        assert!(params.set_ps(&[ps(axis, index)]).is_err());
    }
    assert!(params.set_ps(&[ps(0, 1)]).is_err());
    assert_eq!(params.pv(), [pv(0, 1), pv(2, 99)]);
    assert_eq!(params.ps(), [ps(1, 0), ps(2, 99)]);

    for velref in [-7, -1, 0, 8, 9, 255, 264, 300, 1024, i32::MIN, i32::MAX] {
        assert!(matches!(
            params.set_velref(Some(velref)),
            Err(Error::InvalidArgument { .. })
        ));
    }
    for value in [Some(257), None] {
        params.set_velref(value).unwrap();
        assert_eq!(params.velref(), value);
    }

    for value in [Some(12.5), None] {
        params.set_lonpole(value).unwrap();
        params.set_equinox(value).unwrap();
        assert_eq!([params.lonpole(), params.equinox()], [value; 2]);
    }
    assert!(matches!(
        WcsParams::new(32),
        Err(Error::InvalidArgument { .. })
    ));
}

#[test]
fn defaults_are_those_of_a_header_without_the_keywords() {
    let mut params = WcsParams::new(2).unwrap();
    assert_eq!([params.lonpole(), params.equinox()], [None; 2]);
    assert_eq!(
        (params.latpole(), params.restfrq(), params.restwav()),
        (90.0, None, None)
    );

    // LATPOLE chooses one of two solutions when CRVAL is on the equator.
    params.set_ctype(&["GLON-CAR", "GLAT-CAR"]).unwrap();
    params.set_lonpole(Some(0.0)).unwrap();
    for (latpole, world) in [(None, [10.0, 20.0]), (Some(-90.0), [350.0, -20.0])] {
        let mut params = params.clone();
        if let Some(latpole) = latpole {
            params.set_latpole(latpole).unwrap();
        }
        let wcs = params.into_wcs().unwrap();
        let result = wcs.pixel_to_world(&[10.0, 20.0], FITS).unwrap();
        assert_near(result.values(), &world, 1e-12);
        assert_near(&[wcs.latpole()], &[latpole.unwrap_or(90.0)], 1e-12);
    }
}

#[test]
fn aips_velocity_codes_survive_a_copy() {
    let spectral = |ctype: &str, velref| {
        let mut params = WcsParams::new(1).unwrap();
        params.set_ctype(&[ctype]).unwrap();
        params.set_crval(&[1e9]).unwrap();
        params.set_cdelt(&[1e8]).unwrap();
        params.set_velref(velref).unwrap();
        params.into_wcs()
    };
    let velocity = spectral("VELO-LSR", Some(258)).unwrap();
    assert_eq!(velocity.ctype(), ["VRAD"]);
    assert_eq!(velocity.cunit(), ["m/s"]);
    assert_eq!(velocity.specsys(), "BARYCENT");

    let check = |wcs: Wcs| {
        for wcs in [wcs.clone(), wcs] {
            // 1 GHz * exp(10 * 0.1 GHz / 1 GHz)
            let world = wcs.pixel_to_world(&[10.0], FITS).unwrap();
            assert_near(world.values(), &[1e9 * 1_f64.exp()], 1e-3);
        }
    };
    check(spectral("FREQ-LOG", None).unwrap());
    check(spectral("FREQ-LOG", Some(1)).unwrap());
}

/// A row with constant y must equal the same pixels one by one.
#[test]
fn rows_agree_with_single_points_in_every_projection() {
    for code in [
        "AZP", "SZP", "TAN", "STG", "SIN", "ARC", "ZPN", "ZEA", "AIR", "CYP", "CEA", "CAR", "MER",
        "COP", "COE", "COD", "COO", "SFL", "PAR", "MOL", "AIT", "BON", "PCO", "TSC", "CSC", "QSC",
        "HPX", "XPH",
    ] {
        let mut params = WcsParams::new(2).unwrap();
        params
            .set_ctype(&[format!("RA---{code}"), format!("DEC--{code}")])
            .unwrap();
        params.set_crval(&[40.0, 30.0]).unwrap();
        let pv: &[(usize, f64)] = match code {
            "ZPN" => &[(1, 1.0)],
            "COP" | "COE" | "COD" | "COO" => &[(1, 45.0), (2, 25.0)],
            "BON" => &[(1, 45.0)],
            _ => &[],
        };
        let pv: Vec<_> = pv
            .iter()
            .map(|&(index, value)| PvCard {
                fits_axis: 2,
                index,
                value,
            })
            .collect();
        params.set_pv(&pv).unwrap();
        let wcs = params.into_wcs().unwrap();

        let mut valid = 0;
        for y in (-17_i32..=17).map(|step| f64::from(step) * 5.0 + 0.2) {
            let pixels: Vec<f64> = (-35_i32..=35)
                .flat_map(|step| [f64::from(step) * 5.0 + 0.3, y])
                .collect();
            let row = wcs.pixel_to_world(&pixels, FITS).unwrap();
            for (index, pixel) in pixels.chunks(2).enumerate() {
                let point = wcs.pixel_to_world(pixel, FITS).unwrap();
                assert_eq!(row.status()[index], point.status()[0], "{code} {pixel:?}");
                if point.all_valid() {
                    valid += 1;
                    assert_near(&row.values()[index * 2..][..2], point.values(), 1e-9);
                }
            }
        }
        assert!(valid > 20, "{code}: {valid} valid pixels");
    }
}

/// Table parameters that do not fit together are an error.
#[test]
fn inconsistent_table_parameters_are_an_error() {
    let header =
        cards("NAXIS   = 2\nCTYPE1  = 'WAVE-TAB'\nPS1_0   = 'T'\nPS1_1   = 'C'\nPV1_3   = 2");
    let errors = [
        WcsParams::from_header_cards(&header).unwrap_err(),
        Wcs::from_header_cards(&header).unwrap_err(),
        CelestialWcs::from_header_cards(&header).unwrap_err(),
    ];
    for error in errors {
        assert!(matches!(
            error,
            Error::Library(LibraryError {
                function: "wcspih",
                kind: ErrorKind::InvalidTable,
                ..
            })
        ));
    }
}

#[test]
fn distortions_are_an_error_where_they_would_be_lost() {
    for card in ["D2IMDIS1= 'LOOKUP'", "CPDIS2A = 'Lookup'", "AXISCORR= 1"] {
        assert_eq!(
            Wcs::from_header_cards(&cards(&format!("{SKY}{card}"))).unwrap_err(),
            Error::Unsupported(Unsupported::LookupDistortion)
        );
    }
}

#[test]
fn header_validation_names_what_is_not_supported() {
    for (card, reason) in [
        ("CTYPE40 = 'X'", Unsupported::TooManyAxes),
        ("CD1_32  = 1.0", Unsupported::TooManyAxes),
        ("WCSAXESB= 32", Unsupported::TooManyAxes),
        ("NAXIS   = 99999999999", Unsupported::TooManyAxes),
        ("VELREF  = 1024", Unsupported::Velref),
    ] {
        assert_eq!(
            WcsParams::from_header_cards(&cards(&format!("{SKY}{card}"))).unwrap_err(),
            Error::Unsupported(reason),
            "{card}"
        );
    }
}

/// Port of the closure test in WCSLIB's `C/test/twcs.c`: an oblique slice
/// through a 4-D image with wavelength, logarithmic time and a BON projection.
#[test]
fn twcs_closure() {
    const TOLERANCE: f64 = 1e-10;
    const NAXIS: usize = 4;

    let mut params = WcsParams::new(NAXIS).unwrap();
    params.set_crpix(&[513.0, 0.0, 0.0, 0.0]).unwrap();
    #[rustfmt::skip]
    params.set_pc(&[
        1.1, 0.0, 0.0, 0.0,
        0.0, 1.0, 0.0, 0.1,
        0.0, 0.0, 1.0, 0.0,
        0.0, 0.2, 0.0, 1.0,
    ]).unwrap();
    params
        .set_cdelt(&[-9.635265432e-6, 1.0, 0.1, -1.0])
        .unwrap();
    params
        .set_ctype(&["WAVE-F2W", "XLAT-BON", "TIME-LOG", "XLON-BON"])
        .unwrap();
    params.set_crval(&[0.214982042, -30.0, 1.0, 150.0]).unwrap();
    params.set_lonpole(Some(150.0)).unwrap();
    params.set_latpole(999.0).unwrap();
    params.set_restfrq(Some(1.42040575e9)).unwrap();
    params
        .set_pv(
            &[(4, 1, 0.0), (4, 2, 90.0), (2, 1, -30.0)].map(|(axis, index, value)| PvCard {
                fits_axis: axis,
                index,
                value,
            }),
        )
        .unwrap();
    let wcs = params.into_wcs().unwrap();
    let lng = wcs.longitude_axis().unwrap();
    let lat = wcs.latitude_axis().unwrap();
    let spec = wcs.spectral_axis().unwrap();
    assert_eq!([lng, lat, spec], [3, 1, 0]);

    let mut world1 = vec![0.0; 361 * NAXIS];
    let mut time = 1.0;
    let mut frequency = 1.42040595e9 - 180.0 * 62500.0;
    for row in world1.chunks_mut(NAXIS) {
        row[2] = time;
        row[spec] = 2.99792458e8 / frequency;
        time *= 1.01;
        frequency += 62500.0;
    }
    for latitude in -90_i16..=90 {
        for (longitude, row) in (-180_i16..=180).zip(world1.chunks_mut(NAXIS)) {
            row[lng] = f64::from(longitude);
            row[lat] = f64::from(latitude);
        }
        let pixel1 = wcs.world_to_pixel(&world1, FITS).unwrap();
        let world2 = wcs.pixel_to_world(pixel1.values(), FITS).unwrap();
        let pixel2 = wcs.world_to_pixel(world2.values(), FITS).unwrap();
        for result in [&pixel1, &world2, &pixel2] {
            assert!(result.all_valid(), "{latitude}");
        }
        for (a, b) in pixel1
            .values()
            .chunks(NAXIS)
            .zip(pixel2.values().chunks(NAXIS))
        {
            let residual = a
                .iter()
                .zip(b)
                .map(|(a, b)| (a - b).powi(2))
                .sum::<f64>()
                .sqrt();
            assert!(residual <= TOLERANCE, "{residual:e} at {latitude}");
        }
    }
}

/// Two latitudes of the native pole are equally near to `LATPOLE`. WCSLIB
/// then takes the minus sign in equation (8) of WCS Paper II. With the
/// default `LONPOLE` of 180 this is the northern one, so north is up. The
/// coordinates follow from distances along the central meridian and, for
/// `CAR` and `SFL`, from a right-angled triangle on the sphere.
#[test]
#[ignore = "needs the next update of the bundled WCSLIB"]
fn equally_near_poles_have_a_fixed_choice() {
    for (projection, crval2, latpole, extra) in [
        ("CAR", -66.6_f64, 0.0, ""),
        ("SFL", -66.6, 0.0, ""),
        ("COD", -78.7, -45.0, "PV2_1   = 45.0\nPV2_2   = 25.0\n"),
    ] {
        let header = format!(
            "CTYPE1  = 'RA---{projection}'\nCTYPE2  = 'DEC--{projection}'\nCRVAL2  = {crval2:.1}\n\
             CDELT1  = -1.0\nCDELT2  = 1.0\nLATPOLE = {latpole:.1}\n{extra}"
        );
        let wcs = Wcs::from_header_cards(&cards(&header)).unwrap();
        assert_near(&[wcs.latpole()], &[latpole + 90.0 + crval2], 1e-9);
        let world = wcs.pixel_to_world(&[0.0, 10.0, 0.0, -10.0], FITS).unwrap();
        assert_near(
            world.values(),
            &[0.0, crval2 + 10.0, 0.0, crval2 - 10.0],
            1e-9,
        );

        if projection != "COD" {
            let (sin_x, cos_x) = 10.0_f64.to_radians().sin_cos();
            let (sin_lat, cos_lat) = crval2.to_radians().sin_cos();
            let east = [
                sin_x.atan2(cos_lat * cos_x).to_degrees(),
                (sin_lat * cos_x).asin().to_degrees(),
            ];
            let world = wcs.pixel_to_world(&[-10.0, 0.0], FITS).unwrap();
            assert_near(world.values(), &east, 1e-9);
        }
    }
}
