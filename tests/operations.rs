//! Operations on a whole WCS. Ports the logic of WCSLIB's twcssub, twcsmix,
//! twcscompare and the end of twcsfix.

mod common;

use common::cards;
use wcslib::axis::{AxisAlgorithm, AxisKind};
use wcslib::celestial::CelestialRotation;
use wcslib::compare::{CompareOptions, CrpixComparison};
use wcslib::error::{ErrorKind, Unsupported};
use wcslib::keywords::PvCard;
use wcslib::projection::BoundsChecks;
use wcslib::spectral::{SpectralType, SpectralVariable};
use wcslib::{AxisSelector, Error, PixelOrigin, Wcs, WcsParams};

const FITS: PixelOrigin = PixelOrigin::OneBased;
const C: f64 = 299_792_458.0;
const RESTFRQ: f64 = 1.420_405_75e9;

fn assert_near(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            (a - e).abs() <= tolerance,
            "expected {expected:?}, got {actual:?}"
        );
    }
}

fn world(wcs: &Wcs, pixels: &[f64]) -> Vec<f64> {
    let world = wcs.pixel_to_world(pixels, FITS).unwrap();
    assert!(world.all_valid());
    world.into_values()
}

fn kind(error: Error) -> ErrorKind {
    match error {
        Error::Library(error) => error.kind,
        error => panic!("expected a library error, got {error}"),
    }
}

/// The axes of twcssub.c, with a projection in place of its lookup table.
fn four_axes() -> WcsParams {
    let mut params = WcsParams::new(4).unwrap();
    params.set_crpix(&[1025.0, 64.0, 1.0, 1.0]).unwrap();
    params
        .set_pc(&[
            1.1, 0.0, 0.0, 0.0, //
            0.0, 1.0, 0.0, 0.0, //
            0.0, 0.0, 1.0, 0.1, //
            0.0, 0.0, 0.2, 1.0,
        ])
        .unwrap();
    params.set_cdelt(&[-9.2e-6, 10.0, 1.0, -1.0]).unwrap();
    params.set_cunit(&["m", "s", "deg", "deg"]).unwrap();
    params
        .set_ctype(&["WAVE-F2W", "TIME", "XLAT-SIN", "XLON-SIN"])
        .unwrap();
    params.set_crval(&[0.214982042, -2e3, 35.0, 95.0]).unwrap();
    params
}

#[test]
fn sub_extracts_and_orders_axes_as_twcssub() {
    let wcs = four_axes().into_wcs().unwrap();
    let axes = wcs.axes();
    assert_eq!(
        axes.iter().map(|axis| axis.kind).collect::<Vec<_>>(),
        [
            AxisKind::Spectral,
            AxisKind::Time,
            AxisKind::Latitude,
            AxisKind::Longitude
        ]
    );
    assert_eq!(axes[0].algorithm, AxisAlgorithm::Spectral);
    assert_eq!(axes[3].algorithm, AxisAlgorithm::Projection);

    let (sub, origin) = wcs
        .select_axes(&[
            AxisSelector::Longitude,
            AxisSelector::Latitude,
            AxisSelector::Time,
            AxisSelector::Except(&[AxisKind::Spectral, AxisKind::Stokes]),
            AxisSelector::New,
        ])
        .unwrap();
    assert_eq!(origin, [Some(3), Some(2), Some(1), None]);
    assert_eq!(sub.ctype(), ["XLON-SIN", "XLAT-SIN", "TIME", ""]);
    assert_eq!(sub.crpix(), [1.0, 1.0, 64.0, 0.0]);
    assert_eq!(sub.cdelt(), [-1.0, 1.0, 10.0, 1.0]);
    let pc = [
        1.0, 0.2, 0.0, 0.0, 0.1, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0,
    ];
    assert_eq!(sub.pc(), pc);

    let all = world(&wcs, &[1000.0, 70.0, 3.0, 5.0]);
    let part = world(&sub, &[5.0, 3.0, 70.0, 7.0]);
    assert_near(&part, &[all[3], all[2], all[1], 7.0], 1e-12);
}

#[test]
fn sub_refuses_coupled_axes_as_twcssub() {
    let wcs = four_axes().into_wcs().unwrap();
    let error = wcs
        .select_axes(&[AxisSelector::Longitude, AxisSelector::Spectral])
        .unwrap_err();
    assert_eq!(kind(error), ErrorKind::NonSeparableSubimage);

    // Longitude alone is separable without the matrix, but is no valid WCS.
    let mut params = four_axes();
    let mut unity = vec![0.0; 16];
    unity.iter_mut().step_by(5).for_each(|value| *value = 1.0);
    params.set_pc(&unity).unwrap();
    let wcs = params.into_wcs().unwrap();
    assert!(wcs.to_linear().unwrap().is_unity());
    let error = wcs.select_axes(&[AxisSelector::Longitude]).unwrap_err();
    assert_eq!(kind(error), ErrorKind::InconsistentAxisTypes);
}

#[test]
fn sub_handles_unusual_selections() {
    let wcs = four_axes().into_wcs().unwrap();
    // Repeats count once, and selectors without a match add nothing.
    let (sub, origin) = wcs
        .select_axes(&[
            AxisSelector::Stokes,
            AxisSelector::Axis(1),
            AxisSelector::CubeFace,
            AxisSelector::Axis(1),
            AxisSelector::Time,
        ])
        .unwrap();
    assert_eq!(origin, [Some(1)]);
    assert_eq!(world(&sub, &[65.0]), [-1990.0]);

    // Only new axes, and the largest WCS, also with the axes at its end.
    let new = vec![AxisSelector::New; 31];
    let (sub, _) = wcs.select_axes(&new).unwrap();
    assert_eq!(
        (sub.naxis(), sub.to_linear().unwrap().is_unity()),
        (31, true)
    );
    let mut mixed = vec![AxisSelector::New; 27];
    mixed.push(AxisSelector::Except(&[]));
    let (sub, origin) = wcs.select_axes(&mixed).unwrap();
    assert_eq!(origin[26..], [None, Some(0), Some(1), Some(2), Some(3)]);
    let mut pixel = vec![2.0; 31];
    pixel[27..].copy_from_slice(&[1000.0, 70.0, 3.0, 5.0]);
    assert_near(
        &world(&sub, &pixel)[27..],
        &world(&wcs, &[1000.0, 70.0, 3.0, 5.0]),
        1e-12,
    );
    let (part, _) = sub.select_axes(&[AxisSelector::Celestial]).unwrap();
    assert_eq!(part.ctype(), ["XLAT-SIN", "XLON-SIN"]);

    for selection in [
        &[][..],
        &[AxisSelector::Stokes],
        &[AxisSelector::Except(&[
            AxisKind::Spectral,
            AxisKind::Time,
            AxisKind::Longitude,
            AxisKind::Latitude,
        ])],
        &[AxisSelector::Axis(4)],
        &[AxisSelector::New; 32],
    ] {
        assert!(matches!(
            wcs.select_axes(selection),
            Err(Error::InvalidArgument { .. })
        ));
    }
}

#[test]
fn tiles_can_be_far_apart() {
    let map = |crpix| Wcs::builder(1).crpix([crpix]).build().unwrap();
    let tiling = CompareOptions::new().crpix(CrpixComparison::Tiling);
    let equal = |crpix| map(1.0).compare(&map(crpix), tiling, 0.0).unwrap();
    assert!(equal(3e9) && !equal(1.5));
}

#[test]
fn spectral_keeps_all_spectral_axes_in_order() -> Result<(), Error> {
    let wcs = Wcs::builder(3)
        .ctype(["TIME", "WAVE", "FREQ"])
        .cdelt([10.0, 0.5, 4.0])
        .build()?;
    assert_eq!(wcs.spectral_axis(), Some(1));
    let spectra = wcs.spectral()?;
    assert_eq!(spectra.ctype(), ["WAVE", "FREQ"]);
    assert_eq!(spectra.pixel_to_world_one([2.0, 3.0], FITS)?, [1.0, 12.0]);
    Ok(())
}

#[test]
fn celestial_is_the_sky_plane_of_a_cube() {
    let cube = four_axes().into_wcs().unwrap();
    let sky = cube.celestial().unwrap();
    assert_eq!(
        [sky.longitude_ctype(), sky.latitude_ctype()],
        ["XLON-SIN", "XLAT-SIN"]
    );
    let all = world(&cube, &[1.0, 1.0, 3.0, 5.0]);
    let plane = sky.pixel_to_world(&[[3.0, 5.0]], FITS).unwrap();
    assert_near(&plane.get(0).unwrap().unwrap(), &[all[3], all[2]], 1e-12);

    let (rest, _) = cube.select_axes(&[AxisSelector::Spectral]).unwrap();
    assert!(matches!(rest.celestial(), Err(Error::Unsupported(_))));
    assert_eq!((rest.time_axis(), rest.cubeface_axis()), (None, None));
    assert_eq!(
        sky.as_wcs().spectral().err(),
        Some(Error::Unsupported(Unsupported::NoSpectralAxis))
    );
    let linear = Wcs::builder(2).ctype(["RA", "DEC"]).build().unwrap();
    for mut wcs in [rest, linear] {
        assert_eq!(
            wcs.change_celestial_system(&CelestialRotation::FK5_TO_GALACTIC),
            Err(Error::Unsupported(Unsupported::NoProjection))
        );
    }
    assert_eq!(Wcs::from(sky).naxis(), 2);
}

/// The printout names a source file, but not where it was built.
#[test]
fn description_has_no_build_directory() {
    let wcs = Wcs::builder(2)
        .ctype(["RA---SIN", "DEC--SIN"])
        .build()
        .unwrap();
    assert!(!wcs.pixel_to_world(&[90.0, 90.0], FITS).unwrap().all_valid());
    let text = wcs.describe().unwrap();
    let records: Vec<&str> = text
        .lines()
        .filter(|line| line.contains(" of file "))
        .collect();
    assert!(!records.is_empty(), "{text}");
    for record in records {
        assert!(
            record.contains(" of file ") && !record.contains(['/', '\\']),
            "{record}"
        );
    }
}

/// The center of face 2 is at longitude 90 degrees (FITS Paper II).
/// The face supplied in the world coordinate is ignored.
#[test]
fn cube_face_follows_the_direction_in_any_axis_order() -> Result<(), Error> {
    for (axes, sky, pixel) in [
        (
            ["RA---TSC", "DEC--TSC", "CUBEFACE"],
            [90.0, 0.0, 0.0],
            [0.0, 0.0, 2.0],
        ),
        (
            ["CUBEFACE", "RA---TSC", "DEC--TSC"],
            [0.0, 90.0, 0.0],
            [2.0, 0.0, 0.0],
        ),
    ] {
        let wcs = Wcs::builder(3).ctype(axes).build()?;
        assert_near(&wcs.world_to_pixel_one(sky, FITS)?, &pixel, 1e-10);
    }
    Ok(())
}

/// Positions depend on the face, so it stays with the celestial axes.
#[test]
fn a_quad_cube_keeps_its_face() {
    let header =
        "CTYPE1  = 'RA---QSC'\nCTYPE2  = 'DEC--QSC'\nCTYPE3  = 'CUBEFACE'\nCTYPE4  = 'FREQ'";
    let wcs = Wcs::from_header_cards(&cards(header)).unwrap();
    for axes in [
        &[AxisSelector::Longitude, AxisSelector::Latitude][..],
        &[AxisSelector::CubeFace, AxisSelector::Spectral],
    ] {
        let error = wcs.select_axes(axes).unwrap_err();
        assert!(error.to_string().contains("CUBEFACE"), "{error}");
        assert_eq!(kind(error), ErrorKind::NonSeparableSubimage);
    }
    let (sky, _) = wcs.select_axes(&[AxisSelector::Celestial]).unwrap();
    assert_eq!(sky.naxis(), 3);
    assert_eq!(wcs.spectral().unwrap().ctype(), ["FREQ"]);
}

#[test]
fn sub_takes_a_distortion_along() {
    let header = "WCSAXES = 2\nCTYPE1  = 'RA---TAN-SIP'\nCTYPE2  = 'DEC--TAN-SIP'\n\
        CRVAL1  = 83.0\nCRVAL2  = 22.0\nCD1_1   = -0.01\nCD2_2   = 0.01\n\
        A_ORDER = 2\nA_2_0   = 1.0E-4\nA_1_1   = 3.0E-5\nB_ORDER = 2\nB_0_2   = -2.0E-4\n\
        AP_ORDER= 1\nAP_1_0  = 0.0\nBP_ORDER= 1\nBP_0_1  = 0.0\n";
    let wcs = Wcs::from_header_cards(&cards(header)).unwrap();
    let (swapped, origin) = wcs
        .select_axes(&[
            AxisSelector::New,
            AxisSelector::Latitude,
            AxisSelector::Longitude,
        ])
        .unwrap();
    assert_eq!(origin, [None, Some(1), Some(0)]);
    let sky = world(&wcs, &[100.0, 50.0]);
    assert_near(
        &world(&swapped, &[1.0, 50.0, 100.0]),
        &[1.0, sky[1], sky[0]],
        1e-10,
    );
    let plane = wcs.celestial().unwrap();
    let [lon, lat] = plane.pixel_to_world_one([100.0, 50.0], FITS).unwrap();
    assert_near(&[lon, lat], &sky, 1e-10);
}

#[test]
fn compare_follows_twcscompare() {
    let header = "WCSAXES = 2\nCRPIX1  = 1.0\nCRPIX2  = 1.0\n";
    let read = |text: String| Wcs::from_header_cards(&cards(&text)).unwrap();
    let a = read(header.to_owned());
    let dated = read(format!("{header}DATE-OBS= '2014-01-01T00:00:00'\n"));
    let half = read(header.replace("= 1.0", "= 13.5"));
    let whole = read(header.replace("= 1.0", "= 13.0"));

    let equal = |b: &Wcs, ignore_ancillary, crpix| {
        let mut options = CompareOptions::new().crpix(crpix);
        if ignore_ancillary {
            options = options.ignore_ancillary();
        }
        a.compare(b, options, 0.0).unwrap()
    };
    assert!(equal(&a.clone(), false, CrpixComparison::Match));
    assert!(!equal(&dated, false, CrpixComparison::Match));
    assert!(equal(&dated, true, CrpixComparison::Match));
    assert!(!equal(&half, true, CrpixComparison::Match));
    assert!(!equal(&half, true, CrpixComparison::Tiling));
    assert!(equal(&whole, true, CrpixComparison::Tiling));
    assert!(equal(&half, true, CrpixComparison::Ignore));

    // Two numbers match within half of the tolerance.
    let near = read(header.replace("= 1.0", "= 1.25"));
    let options = CompareOptions::new();
    assert!(a.compare(&near, options, 0.5).unwrap());
    assert!(!a.compare(&near, options, 0.49).unwrap());
    assert!(a.compare(&near, options, -1.0).is_err());
}

#[test]
fn bounds_checks_reject_the_far_side() {
    let header = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCRVAL2  = 90.0\n";
    let mut wcs = Wcs::from_header_cards(&cards(header)).unwrap();
    assert_eq!(wcs.bounds_checks(), BoundsChecks::ALL);
    let far = [0.0, -60.0];
    assert!(!wcs.world_to_pixel(&far, FITS).unwrap().all_valid());
    wcs.set_bounds_checks(BoundsChecks::NONE);
    assert!(wcs.world_to_pixel(&far, FITS).unwrap().all_valid());

    // A clone and the other operations keep the choice.
    assert_eq!(wcs.clone().bounds_checks(), BoundsChecks::NONE);
    let (sub, _) = wcs.select_axes(&[AxisSelector::Celestial]).unwrap();
    assert_eq!(sub.bounds_checks(), BoundsChecks::NONE);
    wcs.change_celestial_system(&CelestialRotation::FK5_TO_GALACTIC)
        .unwrap();
    assert_eq!(wcs.bounds_checks(), BoundsChecks::NONE);
}

#[test]
fn each_bounds_check_rejects_its_own_pixels() {
    // Between two facets near a pole, and beyond 180° of native longitude.
    for (projection, pixel, checks) in [
        ("HPX", [1.0, 80.0], BoundsChecks::HEALPIX_FACETS),
        ("CAR", [200.0, 0.0], BoundsChecks::NATIVE_RANGE),
    ] {
        let header = format!("CTYPE1  = 'RA---{projection}'\nCTYPE2  = 'DEC--{projection}'\n");
        let mut wcs = Wcs::from_header_cards(&cards(&header)).unwrap();
        for (checks, rejected) in [(BoundsChecks::NONE, false), (checks, true)] {
            wcs.set_bounds_checks(checks);
            assert_eq!(wcs.bounds_checks(), checks);
            let valid = wcs.pixel_to_world(&pixel, FITS).unwrap().all_valid();
            assert_eq!(!valid, rejected, "{projection} {checks:?}");
        }
    }
}

#[test]
fn axes_of_a_quad_cube_with_names() {
    let header = "CTYPE1  = 'RA---TSC'\nCTYPE2  = 'DEC--TSC'\nCTYPE3  = 'CUBEFACE'\n\
                  CTYPE4  = 'WAVE-LOG'\nCTYPE5  = 'STOKES'\nCTYPE6  = 'UTC'\nCTYPE7  = 'DOSE'\n\
                  CUNIT4  = 'nm'\nCRVAL4  = 500.0\nCNAME4  = 'Wavelength'\n";
    let wcs = Wcs::from_header_cards(&cards(header)).unwrap();
    assert_eq!(
        [wcs.cubeface_axis(), wcs.spectral_axis(), wcs.time_axis()],
        [Some(2), Some(3), Some(5)]
    );
    let axes = wcs.axes();
    let kinds: Vec<_> = axes
        .iter()
        .map(|axis| (axis.kind, axis.algorithm))
        .collect();
    assert_eq!(
        kinds,
        [
            (AxisKind::Longitude, AxisAlgorithm::Projection),
            (AxisKind::Latitude, AxisAlgorithm::Projection),
            (AxisKind::CubeFace, AxisAlgorithm::Quantized),
            (AxisKind::Spectral, AxisAlgorithm::Logarithmic),
            (AxisKind::Stokes, AxisAlgorithm::Quantized),
            (AxisKind::Time, AxisAlgorithm::Linear),
            (AxisKind::Other, AxisAlgorithm::Linear),
        ]
    );
    assert_eq!(
        [&axes[3].ctype, &axes[3].unit, &axes[3].name],
        ["WAVE-LOG", "m", "Wavelength"]
    );
    assert_eq!(axes[0].name, "");

    let (_, origin) = wcs.select_axes(&[AxisSelector::Celestial]).unwrap();
    assert_eq!(origin, [Some(0), Some(1), Some(2)]);
}

/// A cube with its frequency axis in the middle and the given matrix cards,
/// rotated with `CROTA` if they are only `CDELT`.
fn frequency_cube(matrix: &str) -> Wcs {
    let header = format!(
        "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'FREQ'\nCTYPE3  = 'DEC--TAN'\nCUNIT2  = 'MHz'\n\
         CRVAL1  = 83.0\nCRVAL2  = 1420.0\nCRVAL3  = 22.0\nCRPIX2  = 10.0\n\
         RESTFRQ = 1.42040575E9\nSPECSYS = 'BARYCENT'\n{matrix}"
    );
    let mut params = WcsParams::from_header_cards(&cards(&header)).unwrap();
    if matrix.contains("CDELT") && !matrix.contains("PC") {
        params.set_crota(&[0.0, 0.0, 20.0]).unwrap();
    }
    params.into_wcs().unwrap()
}

#[test]
fn translate_spectral_follows_the_definitions() {
    let pixels: Vec<f64> = (0..50)
        .flat_map(|i| [f64::from(i), f64::from(i * 7), 5.0])
        .collect();
    let matrices = [
        "CDELT1  = -0.1\nCDELT2  = 0.5\nCDELT3  = 0.1\nPC1_3   = 0.2\n",
        "CDELT1  = -0.1\nCDELT2  = 0.5\nCDELT3  = 0.1\n",
        "CD1_1   = -0.1\nCD2_2   = 0.5\nCD3_3   = 0.1\nCD1_3   = 0.02\n",
    ];
    for matrix in matrices {
        let mut wcs = frequency_cube(matrix);
        let original = world(&wcs, &pixels);
        let check = |wcs: &Wcs, convert: &dyn Fn(f64) -> f64| {
            for (row, original) in world(wcs, &pixels).chunks(3).zip(original.chunks(3)) {
                assert_near(&[row[0], row[2]], &[original[0], original[2]], 1e-12);
                let expected = convert(original[1]);
                assert!(((row[1] - expected) / expected).abs() < 1e-9);
            }
        };
        wcs.translate_spectral(SpectralVariable::OpticalVelocity)
            .unwrap();
        assert_eq!((wcs.ctype()[1], wcs.cunit()[1]), ("VOPT-F2W", "m/s"));
        check(&wcs, &|f| C * (RESTFRQ / f - 1.0));
        wcs.translate_spectral(SpectralVariable::VacuumWavelength)
            .unwrap();
        check(&wcs, &|f| C / f);
        wcs.translate_spectral(SpectralVariable::RadioVelocity)
            .unwrap();
        check(&wcs, &|f| C * (1.0 - f / RESTFRQ));
        wcs.translate_spectral(SpectralVariable::Frequency).unwrap();
        check(&wcs, &|f| f);
        assert_eq!(wcs.specsys(), "BARYCENT");
    }

    // A failure carries WCSLIB's cause and changes nothing.
    let mut params = WcsParams::new(1).unwrap();
    params.set_ctype(&["FREQ"]).unwrap();
    params.set_crval(&[1.42e9]).unwrap();
    let mut wcs = params.into_wcs().unwrap();
    let error = wcs
        .translate_spectral(SpectralVariable::RadioVelocity)
        .unwrap_err();
    assert!(error.to_string().contains("rest"), "{error}");
    assert_eq!(kind(error), ErrorKind::InvalidParameter);
    assert_eq!((wcs.ctype()[0], wcs.crval()[0]), ("FREQ", 1.42e9));

    // A certain type is taken if it fits the axis.
    let optical: SpectralType = "VOPT-F2W".parse().unwrap();
    let mut wcs = frequency_cube("CDELT1  = -0.1\nCDELT2  = 0.5\nCDELT3  = 0.1\n")
        .spectral()
        .unwrap();
    assert_eq!(wcs.ctype(), ["FREQ"]);
    wcs.translate_spectral(optical).unwrap();
    assert_eq!(wcs.ctype(), ["VOPT-F2W"]);
    wcs.translate_spectral("FREQ".parse::<SpectralType>().unwrap())
        .unwrap();
    assert_eq!(wcs.ctype(), ["FREQ"]);
    let other: SpectralType = "VOPT".parse().unwrap();
    assert!(wcs.translate_spectral(other).is_err());

    // A velocity beyond that of light has no wavelength.
    let mut params = WcsParams::new(1).unwrap();
    params.set_ctype(&["BETA"]).unwrap();
    params.set_crval(&[1.5]).unwrap();
    params.set_restwav(Some(5e-7)).unwrap();
    let mut wcs = params.into_wcs().unwrap();
    let error = wcs
        .translate_spectral(SpectralVariable::VacuumWavelength)
        .unwrap_err();
    assert!(matches!(error, Error::InvalidArgument { .. }), "{error}");
    assert_eq!((wcs.ctype()[0], wcs.crval()[0]), ("BETA", 1.5));

    let mut image = four_axes()
        .into_wcs()
        .unwrap()
        .select_axes(&[AxisSelector::Celestial])
        .unwrap()
        .0;
    let error = image
        .translate_spectral(SpectralVariable::Frequency)
        .unwrap_err();
    assert_eq!(kind(error), ErrorKind::InvalidSubimage);
}

#[test]
fn a_translated_velocity_ignores_velref() {
    let mut params = WcsParams::new(1).unwrap();
    params.set_ctype(&["FREQ-V2F"]).unwrap();
    params.set_crval(&[1.3e9]).unwrap();
    params.set_restfrq(Some(RESTFRQ)).unwrap();
    params.set_velref(Some(258)).unwrap();
    let mut wcs = params.into_wcs().unwrap();
    wcs.translate_spectral(SpectralVariable::Velocity).unwrap();
    assert_eq!((wcs.ctype()[0], wcs.specsys()), ("VELO", "BARYCENT"));
    let ratio = (1.3e9 / RESTFRQ).powi(2);
    let velocity = C * (1.0 - ratio) / (1.0 + ratio);
    assert_near(&world(&wcs, &[0.0]), &[velocity], 1e-6);
}

/// Rotate a position to galactic coordinates with the formulas of
/// spherical trigonometry.
fn to_galactic(rotation: &CelestialRotation, [ra, dec]: [f64; 2]) -> [f64; 2] {
    let (sin_dec, cos_dec) = dec.to_radians().sin_cos();
    let (sin_pole, cos_pole) = rotation.pole_latitude.to_radians().sin_cos();
    let (sin_ra, cos_ra) = (ra - rotation.new_pole_longitude).to_radians().sin_cos();
    let latitude = (sin_dec * sin_pole + cos_dec * cos_pole * cos_ra).asin();
    let angle = (cos_dec * sin_ra).atan2(sin_dec * cos_pole - cos_dec * sin_pole * cos_ra);
    let longitude = rotation.old_pole_longitude - angle.to_degrees();
    [longitude.rem_euclid(360.0), latitude.to_degrees()]
}

#[test]
fn change_of_celestial_system_keeps_the_sky() {
    let rotation = CelestialRotation::FK5_TO_GALACTIC;
    let cases = [
        ("TAN", ""),
        ("ZEA", "LONPOLE = 150.0\n"),
        ("CAR", ""),
        ("TAN", "PV1_3   = 150.0\n"),
        ("CAR", "PV1_4   = 60.0\n"),
        ("GLS", ""),
        ("NCP", ""),
    ];
    let pixels: Vec<f64> = (-8..8)
        .flat_map(|i| [f64::from(i * 9), f64::from(i * i)])
        .collect();
    for (projection, extra) in cases {
        let header = format!(
            "CTYPE1  = 'RA---{projection}'\nCTYPE2  = 'DEC--{projection}'\nCRVAL1  = 83.0\n\
             CRVAL2  = 22.0\nCDELT1  = -0.1\nCDELT2  = 0.1\nRADESYS = 'FK5'\n{extra}"
        );
        let mut wcs = Wcs::from_header_cards(&cards(&header)).unwrap();
        let original = world(&wcs, &pixels);
        wcs.change_celestial_system(&rotation).unwrap();
        assert_eq!((wcs.radesys(), wcs.equinox()), ("", None));
        assert!(wcs.ctype()[0].starts_with("GLON-"));
        for (row, original) in world(&wcs, &pixels).chunks(2).zip(original.chunks(2)) {
            let expected = to_galactic(&rotation, [original[0], original[1]]);
            assert_near(row, &expected, 1e-10);
        }
        wcs.change_celestial_system(&CelestialRotation::GALACTIC_TO_FK5)
            .unwrap();
        assert_eq!((wcs.radesys(), wcs.equinox()), ("FK5", Some(2000.0)));
        assert_near(&world(&wcs, &pixels), &original, 1e-10);
    }

    let mut wcs = four_axes().into_wcs().unwrap();
    let unknown = CelestialRotation {
        axes: ["FOO", "BAR"],
        ..rotation
    };
    let refused = [
        ["GLAT", "GLON"],
        ["DEC", "RA"],
        ["HPLT", "HPLN"],
        ["", "GLAT"],
    ]
    .map(|axes| CelestialRotation { axes, ..rotation })
    .into_iter()
    .chain([
        CelestialRotation {
            pole_latitude: 91.0,
            ..rotation
        },
        CelestialRotation {
            equinox: Some(0.0),
            ..rotation
        },
    ]);
    for refused in refused {
        let error = wcs.change_celestial_system(&refused).unwrap_err();
        assert!(matches!(error, Error::InvalidArgument { .. }), "{error}");
    }
    let error = wcs.change_celestial_system(&unknown).unwrap_err();
    assert_eq!(kind(error), ErrorKind::InconsistentAxisTypes);
    assert_eq!(wcs.ctype()[3], "XLON-SIN");

    let precessed = CelestialRotation {
        equinox: Some(1975.0),
        ..CelestialRotation::GALACTIC_TO_FK5
    };
    wcs.change_celestial_system(&precessed).unwrap();
    assert_eq!((wcs.radesys(), wcs.equinox()), ("FK5", Some(1975.0)));
}

/// Pixel (-20, 5) of a map with its reference point at the north (1) or south
/// (-1) galactic pole. Astropy's `SkyCoord` converted FK5 J2000 to galactic.
#[test]
fn reference_point_at_a_pole_of_the_new_system() {
    let rotation = CelestialRotation::FK5_TO_GALACTIC;
    for (projection, pole, expected) in [
        ("CAR", 1.0, [198.5833509140, 69.4093283245]),
        ("CAR", -1.0, [47.2804862220, -69.4093283245]),
        ("AIT", 1.0, [198.6861497635, 69.3332455622]),
        ("AIT", -1.0, [47.1776873725, -69.3332455622]),
        ("SFL", -1.0, [47.2302766218, -69.3353063968]),
        ("CEA", -1.0, [47.2980942045, -69.4078444760]),
        ("MOL", 1.0, [201.1850047436, 67.3148555993]),
        ("TSC", -1.0, [46.9681620359, -65.3864023470]),
        ("PCO", -1.0, [46.4381961141, -69.4058802582]),
        ("TAN", 1.0, [198.8956751001, 70.2108201432]),
        ("TAN", -1.0, [46.9681620359, -70.2108201432]),
    ] {
        let mut params = WcsParams::new(2).unwrap();
        let ctype = [format!("RA---{projection}"), format!("DEC--{projection}")];
        params.set_ctype(&ctype).unwrap();
        params.set_radesys("FK5").unwrap();
        let longitude = rotation.new_pole_longitude - if pole > 0.0 { 0.0 } else { 180.0 };
        params
            .set_crval(&[longitude, pole * rotation.pole_latitude])
            .unwrap();
        let mut wcs = params.clone().into_wcs().unwrap();
        wcs.change_celestial_system(&rotation).unwrap();
        assert_near(&world(&wcs, &[-20.0, 5.0]), &expected, 1e-9);

        // CRVAL with seven decimals, as in a header.
        let rounded = [longitude, pole * rotation.pole_latitude].map(|x| (x * 1e7).round() / 1e7);
        params.set_crval(&rounded).unwrap();
        let mut wcs = params.into_wcs().unwrap();
        let original = world(&wcs, &[-20.0, 5.0]);
        wcs.change_celestial_system(&rotation).unwrap();
        let expected = to_galactic(&rotation, [original[0], original[1]]);
        assert_near(&world(&wcs, &[-20.0, 5.0]), &expected, 1e-4);
    }
}

/// The end of twcsfix.c, with its input after the repairs that it tests.
#[test]
fn galactic_pole_and_frequency_as_twcsfix() {
    let mut params = WcsParams::new(3).unwrap();
    params.set_crpix(&[90.0, 90.0, 1.0]).unwrap();
    params.set_cunit(&["arcsec", "arcsec", "km/s"]).unwrap();
    params.set_cdelt(&[-1.0, 1.0, 19.687_170_932_22]).unwrap();
    params
        .set_ctype(&["RA---SIN", "DEC--SIN", "VOPT-F2W"])
        .unwrap();
    params
        .set_crval(&[192.25 * 3600.0, 27.4 * 3600.0, 5_569.271_04])
        .unwrap();
    params.set_restfrq(Some(RESTFRQ)).unwrap();
    params.set_equinox(Some(1950.0)).unwrap();
    // NCP is SIN with this parameter.
    let cotangent = 1.0 / 27.4_f64.to_radians().tan();
    params
        .set_pv(&[PvCard {
            fits_axis: 2,
            index: 2,
            value: cotangent,
        }])
        .unwrap();
    let mut wcs = params.into_wcs().unwrap();
    let field = [1000.0, 1000.0, 1.0];
    assert_near(&world(&wcs, &field)[..2], &[191.964631, 27.650355], 1e-6);

    wcs.change_celestial_system(&CelestialRotation::FK4_TO_GALACTIC)
        .unwrap();
    wcs.translate_spectral(SpectralVariable::Frequency).unwrap();
    assert_eq!(wcs.ctype(), ["GLON-SIN", "GLAT-SIN", "FREQ"]);
    assert_near(wcs.crval(), &[303.0, 90.0, 1_394_500_000.01], 0.02);
    assert_near(wcs.lonpole().as_slice(), &[180.0], 1e-6);
    let world = world(&wcs, &field);
    assert_near(&world[..2], &[168.242805, 89.644021], 1e-6);
    assert_near(&world[2..], &[1_394_500_000.01], 0.02);
}

mod mixed {
    use super::*;
    use wcslib::mixed::{KnownCelestial, KnownPixel, MixedSearch, MixedSolution};

    /// The velocity on the third axis is beyond that of light.
    #[test]
    fn a_solution_without_a_pixel_is_an_error() {
        let wcs = Wcs::builder(3)
            .ctype(["RA---TAN", "DEC--TAN", "VELO-F2V"])
            .crval([10.0, 20.0, 1e6])
            .cdelt([-0.1, 0.1, 1e3])
            .restfrq(1.42e9)
            .build()
            .unwrap();
        let solve = |velocity| {
            wcs.solve_mixed(
                KnownPixel {
                    axis: 0,
                    value: 1.0,
                },
                KnownCelestial::Latitude,
                &[0.0, 20.1, velocity],
                MixedSearch::new([5.0, 15.0]),
                FITS,
            )
        };
        assert!(
            solve(2e6)
                .unwrap()
                .pixel
                .iter()
                .all(|value| value.is_finite())
        );
        assert_eq!(kind(solve(5e9).unwrap_err()), ErrorKind::InvalidWorld);
    }

    /// WCSLIB's twcsmix.c on its graticule, every third degree of latitude.
    #[test]
    fn solutions_close_as_in_twcsmix() {
        const TOLERANCE: f64 = 1e-9;
        for (projection, parameters) in [
            ("ARC", &[][..]),
            ("ZEA", &[]),
            ("CYP", &[3.0, 0.8]),
            ("CEA", &[0.75]),
            ("CAR", &[]),
            ("SFL", &[]),
            ("PAR", &[]),
            ("MOL", &[]),
            ("AIT", &[]),
            ("COE", &[60.0, 15.0]),
            ("COD", &[60.0, 15.0]),
            ("BON", &[30.0]),
            ("PCO", &[]),
            ("TSC", &[]),
            ("QSC", &[]),
        ] {
            let wcs = mix_wcs(projection, parameters);
            let (lng, lat) = (3, 1);
            let mut solved = 0;
            for latitude in (-90..=90).step_by(3).map(f64::from) {
                for longitude in (-180..=180).step_by(15).map(f64::from) {
                    let world = [C / RESTFRQ, latitude, 0.0, longitude];
                    let exact = wcs.world_to_pixel(&world, FITS).unwrap();
                    assert_eq!(common::bits(exact.status()), [0]);
                    let latitudes = [(latitude - 3.7).max(-90.0), (latitude + 7.2).min(90.0)];
                    let longitudes = [(longitude - 9.3).max(-180.0), (longitude + 4.1).min(180.0)];
                    for pixel_axis in [lng, lat] {
                        for (known, span) in [
                            (KnownCelestial::Longitude, latitudes),
                            (KnownCelestial::Latitude, longitudes),
                        ] {
                            let found = wcs
                                .solve_mixed(
                                    KnownPixel {
                                        axis: pixel_axis,
                                        value: exact.values()[pixel_axis],
                                    },
                                    known,
                                    &world,
                                    MixedSearch::new(span).step(1.0),
                                    FITS,
                                )
                                .unwrap_or_else(|error| panic!("{projection} {world:?}: {error}"));
                            closes(&wcs, &found, pixel_axis, exact.values(), &world, TOLERANCE);
                            solved += 1;
                        }
                    }
                }
            }
            assert_eq!(solved, 61 * 25 * 4, "{projection}");
        }
    }

    /// The criterion of twcsmix.c: the solution has the given pixel
    /// coordinate, or it is the original point (at a pole or a cut, one sky
    /// position can have several pixels).
    fn closes(
        wcs: &Wcs,
        found: &MixedSolution,
        pixel_axis: usize,
        exact: &[f64],
        world: &[f64],
        tolerance: f64,
    ) {
        let other = 4 - pixel_axis;
        let again = wcs.world_to_pixel(&found.world, FITS).unwrap();
        let near = |a: f64, b: f64| (a - b).abs() <= tolerance;
        let same_world = near(found.world[1], world[1]) && near(found.world[3], world[3]);
        assert!(
            near(again.values()[pixel_axis], exact[pixel_axis])
                || (same_world && near(found.pixel[other], exact[other])),
            "{:?} {world:?}: {found:?}",
            wcs.ctype()
        );
    }

    /// The header of twcsmix.c.
    fn mix_wcs(projection: &str, parameters: &[f64]) -> Wcs {
        let mut params = WcsParams::new(4).unwrap();
        params.set_crpix(&[513.0, 0.0, 0.0, 0.0]).unwrap();
        params
            .set_pc(&[
                1.1, 0.0, 0.0, 0.0, //
                0.0, 1.0, 0.0, 0.1, //
                0.0, 0.0, 1.0, 0.0, //
                0.0, 0.2, 0.0, 1.0,
            ])
            .unwrap();
        params
            .set_cdelt(&[-9.635265432e-6, 1.0, 1.0, -1.0])
            .unwrap();
        let ctype = [
            "WAVE-F2W",
            &format!("XLAT-{projection}"),
            "TIME",
            &format!("XLON-{projection}"),
        ];
        params.set_ctype(&ctype).unwrap();
        params
            .set_crval(&[0.214982042, -30.0, -2e3, 150.0])
            .unwrap();
        params.set_lonpole(Some(150.0)).unwrap();
        params.set_latpole(999.0).unwrap();
        params.set_restfrq(Some(RESTFRQ)).unwrap();
        let mut pv = vec![
            PvCard {
                fits_axis: 4,
                index: 1,
                value: 0.0,
            },
            PvCard {
                fits_axis: 4,
                index: 2,
                value: 90.0,
            },
        ];
        pv.extend((1..).zip(parameters).map(|(index, &value)| PvCard {
            fits_axis: 2,
            index,
            value,
        }));
        params.set_pv(&pv).unwrap();
        params.into_wcs().unwrap()
    }

    #[test]
    fn a_solution_is_a_complete_coordinate() {
        let wcs = mix_wcs("BON", &[30.0]);
        let given = [0.21, 10.0, -1990.0, 100.0];
        let target = wcs.world_to_pixel(&given, PixelOrigin::ZeroBased).unwrap();
        let search = MixedSearch::new([20.0, -5.0]);
        let found = wcs
            .solve_mixed(
                KnownPixel {
                    axis: 1,
                    value: target.values()[1],
                },
                KnownCelestial::Longitude,
                &[0.21, f64::NAN, -1990.0, 100.0],
                search,
                PixelOrigin::ZeroBased,
            )
            .unwrap();
        assert_near(&found.world, &given, 1e-8);
        assert_near(&found.pixel, target.values(), 1e-8);
        let steps = wcs
            .world_to_pixel_steps(&found.world, PixelOrigin::ZeroBased)
            .unwrap();
        assert_near(&found.intermediate, steps.intermediate(), 1e-10);
        assert_near(&found.native, &steps.native()[0], 1e-10);
    }

    #[test]
    fn step_halvings_and_limits_of_a_search() {
        // Around the pole the first pixel coordinate is 30 sin(longitude).
        let header = "CTYPE1  = 'RA---ARC'\nCTYPE2  = 'DEC--ARC'\nCRVAL2  = 90.0\nLONPOLE = 0.0\n";
        let wcs = Wcs::from_header_cards(&cards(header)).unwrap();
        let sign = wcs.world_to_pixel(&[90.0, 60.0], FITS).unwrap().values()[0] / 30.0;
        assert_near(&[sign.abs()], &[1.0], 1e-9);
        let solve = |search| {
            wcs.solve_mixed(
                KnownPixel {
                    axis: 0,
                    value: sign * 15.0,
                },
                KnownCelestial::Latitude,
                &[0.0, 60.0],
                search,
                FITS,
            )
            .map(|solution| solution.world[0])
        };
        // The search starts at the upper limit. A small step finds the next
        // solution, a large one skips two of the four.
        let search = MixedSearch::new([0.0, 540.0]);
        assert_near(&[solve(search.step(1.0)).unwrap()], &[510.0], 1e-6);
        assert_near(&[solve(search.step(200.0)).unwrap()], &[150.0], 1e-6);
        // Five halvings of this step still jump over the whole interval.
        let search = search.step(540.0 * 40.0);
        assert_eq!(kind(solve(search).unwrap_err()), ErrorKind::NoSolution);
        assert!(solve(search.halvings(10)).is_ok());

        let invalid = |known, world: [f64; 2], search| {
            let result = wcs.solve_mixed(
                KnownPixel {
                    axis: 0,
                    value: 0.0,
                },
                known,
                &world,
                search,
                FITS,
            );
            assert!(matches!(result, Err(Error::InvalidArgument { .. })));
        };
        let (longitude, latitude) = (KnownCelestial::Longitude, KnownCelestial::Latitude);
        invalid(longitude, [0.0, 0.0], MixedSearch::new([60.0, 90.1]));
        let short = wcs.solve_mixed(
            KnownPixel {
                axis: 0,
                value: 0.0,
            },
            longitude,
            &[0.0],
            MixedSearch::new([0.0, 10.0]),
            FITS,
        );
        assert!(matches!(short, Err(Error::InvalidArgument { .. })));
        invalid(latitude, [0.0, 90.1], MixedSearch::new([0.0, 10.0]));
        invalid(
            latitude,
            [0.0, 60.0],
            MixedSearch::new([0.0, 10.0]).step(1e-10),
        );
        // The default step is a tenth of the interval, which can be a point.
        invalid(latitude, [0.0, 60.0], MixedSearch::new([0.0, 1e-9]));
        assert_near(
            &[solve(MixedSearch::new([30.0; 2])).unwrap()],
            &[30.0],
            1e-6,
        );
    }

    #[test]
    fn searches_without_a_solution_can_be_repeated() {
        let header = "CTYPE1  = 'RA---STG'\nCTYPE2  = 'DEC--STG'\nCRVAL2  = 30.0\n";
        let wcs = Wcs::from_header_cards(&cards(header)).unwrap();
        let solve = |longitude, pixel| {
            wcs.solve_mixed(
                KnownPixel {
                    axis: 0,
                    value: pixel,
                },
                KnownCelestial::Longitude,
                &[longitude, 0.0],
                MixedSearch::new([-80.3, 79.9]).step(1.0),
                PixelOrigin::ZeroBased,
            )
        };
        // The meridian through the far pole of the projection is a straight
        // line of pixels, at -1 with the first pixel at 0.
        for _ in 0..3 {
            assert_eq!(
                kind(solve(180.0, 50.0).unwrap_err()),
                ErrorKind::InvalidWorld
            );
            assert_eq!(kind(solve(0.0, 50.0).unwrap_err()), ErrorKind::NoSolution);
        }
        assert_near(&solve(0.0, -1.0).unwrap().pixel[..1], &[-1.0], 1e-9);
        assert!(matches!(
            solve(f64::NAN, 0.0),
            Err(Error::InvalidArgument { .. })
        ));
    }
}

#[test]
fn description_has_all_parts() {
    let wcs = four_axes().into_wcs().unwrap();
    let text = wcs.describe().unwrap();
    for expected in ["naxis: 4", "\"WAVE-F2W\"", "lin.*", "cel.*"] {
        assert!(text.contains(expected), "{expected} in {text}");
    }
}
