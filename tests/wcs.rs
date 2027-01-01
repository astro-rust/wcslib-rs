//! N-axis transforms and construction from parameters.

mod common;

use common::cards;
use wcslib_rust::{
    CelestialWcs, Error, ErrorKind, LibraryError, MatrixForm, PixelOrigin, PsCard, PvCard, Wcs,
    WcsParams,
};

const FITS: PixelOrigin = PixelOrigin::FitsOneBased;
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
    let image = CelestialWcs::from_fits_cards(&cards(SKY)).unwrap();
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
        assert_eq!(wcs.axis_types()[..3], [2200, 2201, 3000]);
        assert_eq!(wcs.cunit()[..3], ["deg", "deg", "Hz"]);
        assert_eq!(wcs.lonpole(), Some(180.0));

        // Channel k is at 1420 MHz + (k - 2) * 0.5 MHz, Stokes plane s is s + 1.
        let mut pixels = Vec::new();
        let mut expected = Vec::new();
        for (i, (pixel, world)) in (0_u8..=255).cycle().zip(sky_pixels.iter().zip(&sky)) {
            let channel = f64::from(i);
            let plane = f64::from(i % 4);
            let [lon, lat] = world.unwrap();
            pixels.extend(&[pixel[0], pixel[1], channel, plane][..naxis]);
            expected.extend(&[lon, lat, 1.42e9 + (channel - 2.0) * 5e5, plane + 1.0][..naxis]);
        }
        let world = wcs.pixel_to_world(&pixels, ZERO).unwrap();
        assert!(world.status.iter().all(|&status| status == 0));
        for (row, expected) in world.coords.chunks(naxis).zip(expected.chunks(naxis)) {
            assert_near(&row[..2], &expected[..2], 1e-12);
            assert_near(&row[2..], &expected[2..], 1e-6);
        }
        let back = wcs.world_to_pixel(&world.coords, ZERO).unwrap();
        assert!(back.status.iter().all(|&status| status == 0));
        assert_near(&back.coords, &pixels, 1e-9);
    }
}

#[test]
fn invalid_rows_hold_nan_and_keep_their_place() {
    let wcs = Wcs::from_fits_cards(&cards(&format!("{SKY}{FREQUENCY}"))).unwrap();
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
    for (row, &status) in steps.status.iter().enumerate() {
        let coords = &steps.coords[row * 3..][..3];
        let values = [
            steps.phi[row],
            steps.theta[row],
            steps.intermediate[row * 3],
        ];
        let expected = if outside.contains(&row) {
            0b011
        } else if not_a_number.contains(&row) {
            0b100
        } else {
            0
        };
        assert_eq!(status, expected, "row {row}");
        if expected == 0 {
            assert_near(coords, &[83.0, 22.0, 1.42e9], 1e-6);
            assert_near(&values[1..], &[90.0, 0.0], 1e-10);
        } else {
            assert!(coords.iter().chain(&values).all(|value| value.is_nan()));
        }
    }

    // The inverse goes through the same native coordinates.
    let forward = wcs.pixel_to_world_steps(&[140.0, 50.0, 3.0], FITS).unwrap();
    let inverse = wcs.world_to_pixel_steps(&forward.coords, FITS).unwrap();
    assert_near(&inverse.coords, &[140.0, 50.0, 3.0], 1e-9);
    assert_near(&inverse.intermediate, &forward.intermediate, 1e-6);
    assert_near(&inverse.phi, &forward.phi, 1e-9);
    assert_near(&inverse.theta, &forward.theta, 1e-9);
    assert!(forward.theta[0] < 89.9);

    let (mut world, mut status) = ([0.0; 6], [9; 2]);
    wcs.pixel_to_world_into(&pixels[..6], FITS, &mut world, &mut status)
        .unwrap();
    assert_eq!(status, [0b011, 0b100]);
    assert!(world.iter().all(|value| value.is_nan()));
    assert!(matches!(
        wcs.pixel_to_world_into(&pixels[..6], FITS, &mut world, &mut status[..1]),
        Err(Error::InvalidArgument(_))
    ));
    assert!(matches!(
        wcs.pixel_to_world(&pixels[..4], FITS),
        Err(Error::InvalidArgument(_))
    ));
    assert!(wcs.pixel_to_world(&[], FITS).unwrap().coords.is_empty());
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
    let header = Wcs::from_fits_cards(&cards(SKY)).unwrap();
    let expected = header.pixel_to_world(&pixels, FITS).unwrap();
    for (params, form) in [
        (pc, MatrixForm::Pc),
        (cd, MatrixForm::Cd),
        (crota, MatrixForm::Crota),
    ] {
        assert_eq!(params.matrix_form(), form);
        let wcs = params.set().unwrap();
        // A copy repeats the setup and must not change the result.
        for wcs in [wcs.clone(), wcs] {
            let world = wcs.pixel_to_world(&pixels, FITS).unwrap();
            assert_eq!(world.status, [0; 3]);
            assert_near(&world.coords, &expected.coords, 1e-12);
        }
    }

    for mut moved in [header.to_params().unwrap(), header.into_params()] {
        moved.set_crval(&[10.0, 22.0]).unwrap();
        let world = moved.set().unwrap().pixel_to_world(&pixels, FITS).unwrap();
        for (row, original) in world.coords.chunks(2).zip(expected.coords.chunks(2)) {
            assert_near(row, &[original[0] - 73.0, original[1]], 1e-12);
        }
    }
}

#[test]
fn failed_setup_reports_the_message_of_wcslib() {
    let mut unknown = WcsParams::new(2).unwrap();
    unknown.set_ctype(&["RA---FOO", "DEC--BAR"]).unwrap();
    assert_eq!(
        unknown.set().unwrap_err(),
        Error::Library(LibraryError {
            function: "wcsset",
            kind: ErrorKind::InconsistentAxisTypes,
            status: 4,
            // The text that twcs.c expects.
            message: "Unrecognized projection code (FOO in CTYPE1)".to_owned(),
        })
    );

    let mut singular = WcsParams::new(2).unwrap();
    singular.set_pc(&[1.0, 1.0, 0.0, 0.0]).unwrap();
    let Err(Error::Library(error)) = singular.set() else {
        panic!("a singular matrix must fail");
    };
    assert_eq!(error.kind, ErrorKind::SingularMatrix);
    assert!(error.message.contains("singular"), "{}", error.message);
}

#[test]
fn setters_refuse_values_that_wcslib_does_not_check() {
    let mut params = WcsParams::new(2).unwrap();
    let pv = |axis, index| PvCard {
        axis,
        index,
        value: 0.0,
    };
    let ps = |axis, index| PsCard {
        axis,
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

    for velref in [-7, -1, 8, 9, 255, 264, 300, 1024, i32::MIN, i32::MAX] {
        assert!(matches!(
            params.set_velref(velref),
            Err(Error::InvalidArgument(_))
        ));
    }
    params.set_velref(257).unwrap();
    assert_eq!(params.velref(), 257);

    for value in [Some(12.5), None] {
        params.set_lonpole(value).unwrap();
        params.set_equinox(value).unwrap();
        assert_eq!([params.lonpole(), params.equinox()], [value; 2]);
    }
    assert!(matches!(WcsParams::new(32), Err(Error::InvalidArgument(_))));
}

#[test]
fn defaults_are_those_of_a_header_without_the_keywords() {
    let mut params = WcsParams::new(2).unwrap();
    assert_eq!([params.lonpole(), params.equinox()], [None; 2]);
    assert_eq!(
        [params.latpole(), params.restfrq(), params.restwav()],
        [90.0, 0.0, 0.0]
    );

    // LATPOLE chooses one of two solutions when CRVAL is on the equator.
    params.set_ctype(&["GLON-CAR", "GLAT-CAR"]).unwrap();
    params.set_lonpole(Some(0.0)).unwrap();
    for (latpole, world) in [(None, [10.0, 20.0]), (Some(-90.0), [350.0, -20.0])] {
        let mut params = params.clone();
        if let Some(latpole) = latpole {
            params.set_latpole(latpole).unwrap();
        }
        let wcs = params.set().unwrap();
        let result = wcs.pixel_to_world(&[10.0, 20.0], FITS).unwrap();
        assert_near(&result.coords, &world, 1e-12);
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
        params.set()
    };
    let velocity = spectral("VELO-LSR", 258).unwrap();
    assert_eq!(velocity.ctype(), ["VRAD"]);
    assert_eq!(velocity.cunit(), ["m/s"]);
    assert_eq!(velocity.specsys(), "BARYCENT");

    let check = |wcs: Wcs| {
        for wcs in [wcs.clone(), wcs] {
            // 1 GHz * exp(10 * 0.1 GHz / 1 GHz)
            let world = wcs.pixel_to_world(&[10.0], FITS).unwrap();
            assert_near(&world.coords, &[1e9 * 1_f64.exp()], 1e-3);
        }
    };
    check(spectral("FREQ-LOG", 0).unwrap());
    #[cfg(wcslib_fixes)]
    check(spectral("FREQ-LOG", 1).unwrap());
    #[cfg(not(wcslib_fixes))]
    for (ctype, velref) in [("FREQ-LOG", 1), ("FREQ-----SIP", 0)] {
        assert!(matches!(
            spectral(ctype, velref),
            Err(Error::UnsupportedHeader(_))
        ));
    }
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
                axis: 2,
                index,
                value,
            })
            .collect();
        params.set_pv(&pv).unwrap();
        let wcs = params.set().unwrap();

        let mut valid = 0;
        for y in (-17_i32..=17).map(|step| f64::from(step) * 5.0 + 0.2) {
            let pixels: Vec<f64> = (-35_i32..=35)
                .flat_map(|step| [f64::from(step) * 5.0 + 0.3, y])
                .collect();
            let row = wcs.pixel_to_world(&pixels, FITS).unwrap();
            for (index, pixel) in pixels.chunks(2).enumerate() {
                let point = wcs.pixel_to_world(pixel, FITS).unwrap();
                assert_eq!(row.status[index], point.status[0], "{code} {pixel:?}");
                if point.status[0] == 0 {
                    valid += 1;
                    assert_near(&row.coords[index * 2..][..2], &point.coords, 1e-9);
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
        WcsParams::from_fits_cards(&header).unwrap_err(),
        Wcs::from_fits_cards(&header).unwrap_err(),
        CelestialWcs::from_fits_cards(&header).unwrap_err(),
    ];
    for error in errors {
        #[cfg(not(wcslib_fixes))]
        assert_eq!(error, Error::UnsupportedHeader("tabular coordinates"));
        #[cfg(wcslib_fixes)]
        assert!(matches!(
            error,
            Error::Library(LibraryError {
                function: "wcspih",
                kind: ErrorKind::InvalidTable,
                ..
            })
        ));
    }

    // An unterminated string continues on the next card.
    #[cfg(not(wcslib_fixes))]
    assert_eq!(
        Wcs::from_fits_cards(&cards(&format!("CTYPE1  = {:>70}\nWAV-TAB'", "'"))).unwrap_err(),
        Error::UnsupportedHeader("tabular coordinates")
    );
}

#[test]
fn distortions_are_an_error_where_they_would_be_lost() {
    for card in ["D2IMDIS1= 'LOOKUP'", "CPDIS2A = 'Lookup'", "AXISCORR= 1"] {
        assert_eq!(
            Wcs::from_fits_cards(&cards(&format!("{SKY}{card}"))).unwrap_err(),
            Error::UnsupportedHeader("lookup-table distortions")
        );
    }
}

#[test]
fn header_validation_names_what_is_not_supported() {
    for (card, reason) in [
        ("CTYPE40 = 'X'", "more axes than WCSLIB supports"),
        ("CD1_32  = 1.0", "more axes than WCSLIB supports"),
        ("WCSAXESB= 32", "more axes than WCSLIB supports"),
        ("NAXIS   = 99999999999", "more axes than WCSLIB supports"),
        ("VELREF  = 1024", "VELREF outside the AIPS convention"),
        #[cfg(not(wcslib_fixes))]
        ("A_2_0   = 1E-5", "image distortions"),
        #[cfg(not(wcslib_fixes))]
        ("WAT1_001= 'wtype=tnx'", "image distortions"),
        #[cfg(not(wcslib_fixes))]
        ("DQ1     = 'NAXES: 2'", "image distortions"),
        #[cfg(not(wcslib_fixes))]
        ("PLTRAH  = 1.0", "image distortions"),
        #[cfg(not(wcslib_fixes))]
        ("CTYPE1A = 'RA---TPV'", "image distortions"),
    ] {
        assert_eq!(
            WcsParams::from_fits_cards(&cards(&format!("{SKY}{card}"))).unwrap_err(),
            Error::UnsupportedHeader(reason),
            "{card}"
        );
    }

    // The same axis types are refused when they are set directly.
    #[cfg(not(wcslib_fixes))]
    for code in ["TPV", "TPU", "TNX", "ZPX"] {
        let mut params = WcsParams::new(2).unwrap();
        params
            .set_ctype(&[format!("RA---{code}"), format!("DEC--{code}")])
            .unwrap();
        assert_eq!(
            params.set().unwrap_err(),
            Error::UnsupportedHeader("image distortions")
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
    params.set_restfrq(1.42040575e9).unwrap();
    params
        .set_pv(
            &[(4, 1, 0.0), (4, 2, 90.0), (2, 1, -30.0)].map(|(axis, index, value)| PvCard {
                axis,
                index,
                value,
            }),
        )
        .unwrap();
    let wcs = params.set().unwrap();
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
        let world2 = wcs.pixel_to_world(&pixel1.coords, FITS).unwrap();
        let pixel2 = wcs.world_to_pixel(&world2.coords, FITS).unwrap();
        for status in [&pixel1.status, &world2.status, &pixel2.status] {
            assert!(status.iter().all(|&status| status == 0), "{latitude}");
        }
        for (a, b) in pixel1.coords.chunks(NAXIS).zip(pixel2.coords.chunks(NAXIS)) {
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
