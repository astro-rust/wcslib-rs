//! Combinations of features that belong to different modules: lookup tables,
//! distortions, spectral translation, changes of the celestial system,
//! extraction of axes, and header output on one WCS.
//!
//! Expected values are computed here from the definitions in the FITS WCS
//! papers, without WCSLIB.

mod common;

use common::{cards, keyrec_cards};
use wcslib_rust::celestial::CelestialRotation;
use wcslib_rust::keywords::PvCard;
use wcslib_rust::spectral::SpectralVariable;
use wcslib_rust::tabular::{TableArray, TableData, TableRequest};
use wcslib_rust::{AxisSelector, Error, PixelOrigin, Status, Wcs, WcsParams};

const FITS: PixelOrigin = PixelOrigin::OneBased;
/// Speed of light in m/s.
const C: f64 = 299_792_458.0;

fn wcs(text: &str) -> Wcs {
    Wcs::from_header_cards(&cards(text)).unwrap()
}

#[track_caller]
fn assert_close(actual: &[f64], expected: &[f64], relative: f64, absolute: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            (a - e).abs() <= absolute + relative * e.abs(),
            "{actual:?} differs from {expected:?}"
        );
    }
}

fn masks(status: &[Status]) -> Vec<u32> {
    status.iter().map(|status| status.bits()).collect()
}

/// Galactic longitude and latitude of an FK5 J2000 position in degrees.
fn galactic([ra, dec]: [f64; 2]) -> [f64; 2] {
    // North galactic pole, and galactic longitude of the north celestial pole.
    let (pole_ra, pole_dec, node) = (
        192.859_481_206_534_8,
        27.128_251_180_856_22,
        122.931_918_568_002_6,
    );
    let (sin_a, cos_a) = f64::to_radians(ra - pole_ra).sin_cos();
    let (sin_d, cos_d) = dec.to_radians().sin_cos();
    let (sin_p, cos_p) = f64::to_radians(pole_dec).sin_cos();
    let x = sin_d * cos_p - cos_d * sin_p * cos_a;
    let longitude = node - (cos_d * sin_a).atan2(x).to_degrees();
    let latitude = (sin_d * sin_p + cos_d * cos_p * cos_a).asin();
    [longitude.rem_euclid(360.0), latitude.to_degrees()]
}

const SIP_SKY: &str = "\
NAXIS   = 3
CTYPE1  = 'RA---TAN-SIP'
CTYPE2  = 'DEC--TAN-SIP'
CRPIX1  = 100.0
CRPIX2  = 120.0
CRVAL1  = 83.6
CRVAL2  = 22.0
CD1_1   = -2.0E-4
CD1_2   = 3.0E-5
CD2_1   = 3.0E-5
CD2_2   = 2.0E-4
A_ORDER = 2
A_2_0   = 3.0E-5
A_1_1   = -1.0E-5
B_ORDER = 2
B_0_2   = 4.0E-5
";

/// Position of a pixel of [`SIP_SKY`]: SIP, CD matrix, and gnomonic
/// deprojection.
fn sip_sky(p: f64, q: f64) -> [f64; 2] {
    let (u, v) = (p - 100.0, q - 120.0);
    let (f, g) = (u + 3e-5 * u * u - 1e-5 * u * v, v + 4e-5 * v * v);
    let x = f64::to_radians(-2e-4 * f + 3e-5 * g);
    let y = f64::to_radians(3e-5 * f + 2e-4 * g);
    let (sin_d, cos_d) = 22_f64.to_radians().sin_cos();
    let depth = cos_d - y * sin_d;
    [
        83.6 + x.atan2(depth).to_degrees(),
        (sin_d + y * cos_d).atan2(x.hypot(depth)).to_degrees(),
    ]
}

/// The pixels are within the table of [`load_table`].
const PIXELS: [f64; 15] = [
    1.0, 1.0, 1.0, 100.0, 120.0, 2.5, 250.0, 30.0, 4.0, 300.0, 400.0, 7.5, 10.0, 200.0, 8.0,
];

fn load_table(request: &TableRequest) -> Result<TableData, Error> {
    Ok(if request.kind == TableArray::Coordinates {
        TableData::new(vec![4.0e-7, 5.0e-7, 5.5e-7, 7.0e-7], vec![1, 4])
    } else {
        TableData::new(vec![1.0, 2.0, 4.0, 8.0], vec![4])
    })
}

#[test]
fn cube_with_sip_and_a_wavelength_table() {
    let text = format!(
        "{SIP_SKY}CTYPE3  = 'WAVE-TAB'
CUNIT3  = 'm'
CRPIX3  = 1.0
CRVAL3  = 1.0
CD3_3   = 1.0
PS3_0   = 'WCS-TAB'
PS3_1   = 'COORDS'
PS3_2   = 'INDEX'
"
    );
    let cube = WcsParams::from_header_cards(&cards(&text))
        .unwrap()
        .into_wcs_with_tables(load_table)
        .unwrap();

    // Linear interpolation in the table at the index values of the pixels.
    let wavelengths = [4.0e-7, 5.125e-7, 5.5e-7, 6.8125e-7, 7.0e-7];
    let sky: Vec<[f64; 2]> = PIXELS.chunks(3).map(|p| sip_sky(p[0], p[1])).collect();
    let rows = |positions: &[[f64; 2]]| -> Vec<f64> {
        let rows = positions.iter().zip(wavelengths);
        rows.flat_map(|(s, w)| [s[0], s[1], w]).collect()
    };
    let expected = rows(&sky);

    let world = cube.pixel_to_world(&PIXELS, FITS).unwrap();
    assert_close(world.values(), &expected, 1e-13, 0.0);
    let pixels = cube.world_to_pixel(world.values(), FITS).unwrap();
    assert_close(pixels.values(), &PIXELS, 0.0, 1e-8);
    assert_eq!(cube.clone().pixel_to_world(&PIXELS, FITS).unwrap(), world);

    // The sky and the spectral axis on their own.
    let (image, _) = cube.select_axes(&[AxisSelector::Celestial]).unwrap();
    let image_pixels: Vec<f64> = PIXELS.chunks(3).flat_map(|p| [p[0], p[1]]).collect();
    let image_world = image.pixel_to_world(&image_pixels, FITS).unwrap();
    assert_close(image_world.values(), sky.as_flattened(), 1e-13, 0.0);
    let (spectrum, _) = cube.select_axes(&[AxisSelector::Spectral]).unwrap();
    let channels: Vec<f64> = PIXELS.chunks(3).map(|p| p[2]).collect();
    let spectrum_world = spectrum.pixel_to_world(&channels, FITS).unwrap();
    assert_close(spectrum_world.values(), &wavelengths, 1e-14, 0.0);

    // A header holds the references to the table, not its values.
    let header = cube.to_header().unwrap();
    let reread = WcsParams::from_header_cards(&header)
        .unwrap()
        .into_wcs_with_tables(load_table)
        .unwrap();
    let reread = reread.pixel_to_world(&PIXELS, FITS).unwrap();
    assert_close(reread.values(), &expected, 1e-11, 0.0);

    let mut rotated = cube;
    rotated
        .change_celestial_system(&CelestialRotation::FK5_TO_GALACTIC)
        .unwrap();
    let positions: Vec<[f64; 2]> = sky.iter().copied().map(galactic).collect();
    let world = rotated.pixel_to_world(&PIXELS, FITS).unwrap();
    assert_close(world.values(), &rows(&positions), 0.0, 1e-10);
}

#[test]
fn spectral_translation_with_a_cd_matrix_and_sip() {
    let rest = 1.420405752e9;
    let cube = wcs(&format!(
        "{SIP_SKY}CTYPE3  = 'FREQ'
CUNIT3  = 'GHz'
CRPIX3  = 5.0
CRVAL3  = 1.41
CD3_3   = 1.0E-4
RESTFRQ = 1.420405752E9
"
    ));
    let optical = |f: f64| C * (rest / f - 1.0);
    let radio = |f: f64| C * (1.0 - f / rest);
    let wavelength = |f: f64| C / f;
    let velocity = |f: f64| C * (rest * rest - f * f) / (rest * rest + f * f);
    let cases: [(SpectralVariable, &dyn Fn(f64) -> f64); 4] = [
        (SpectralVariable::OpticalVelocity, &optical),
        (SpectralVariable::RadioVelocity, &radio),
        (SpectralVariable::VacuumWavelength, &wavelength),
        (SpectralVariable::Velocity, &velocity),
    ];
    for (variable, convert) in cases {
        let mut translated = cube.clone();
        translated.translate_spectral(variable).unwrap();
        let world = translated.pixel_to_world(&PIXELS, FITS).unwrap();
        for (row, pixel) in world.values().chunks(3).zip(PIXELS.chunks(3)) {
            assert_close(&row[..2], &sip_sky(pixel[0], pixel[1]), 1e-13, 0.0);
            let frequency = 1.41e9 + 1e5 * (pixel[2] - 5.0);
            assert_close(&row[2..], &[convert(frequency)], 1e-12, 0.0);
        }
        let pixels = translated.world_to_pixel(world.values(), FITS).unwrap();
        assert_close(pixels.values(), &PIXELS, 0.0, 1e-7);
    }
}

/// An axis number of 0 stands for the latitude axis, which is absent here.
#[test]
fn header_of_a_pixel_list_without_a_latitude_axis() {
    let mut params = WcsParams::new(1).unwrap();
    let latitude = PvCard {
        fits_axis: 0,
        index: 4,
        value: 2.0,
    };
    let first = PvCard {
        fits_axis: 1,
        index: 7,
        value: 2.5,
    };
    params.set_pv(&[latitude, first]).unwrap();
    params.set_pixel_list_columns(&[Some(3)]).unwrap();
    let header = params.into_wcs().unwrap().to_header().unwrap();
    let parameters: Vec<&[u8]> = header
        .iter()
        .map(|card| &card[..8])
        .filter(|keyword| keyword.starts_with(b"TV") || keyword.starts_with(b"V"))
        .collect();
    assert_eq!(parameters, [b"TV3_7   "]);
}

#[test]
fn dss_plate_solution_with_a_third_axis() {
    let image = keyrec_cards("DSS.keyrec");
    let mut cube = cards("WCSAXES = 3");
    let skipped = |card: &[u8; 80]| card.starts_with(b"NAXIS ") || card.starts_with(b"END");
    cube.extend(image.iter().filter(|card| !skipped(card)));
    cube.extend(cards("CTYPE3  = 'LINEAR'\nCDELT3  = 2.0"));

    let image = Wcs::from_header_cards(&image).unwrap();
    let cube = Wcs::from_header_cards(&cube).unwrap();
    let position = image
        .pixel_to_world(&[10.0, 200.0], FITS)
        .unwrap()
        .into_values();
    // From the plate solution polynomials in the header.
    let plate = [81.993_491_527_412_6, -12.765_117_002_171_4];
    assert_close(&position, &plate, 0.0, 1e-9);
    let world = cube.pixel_to_world(&[10.0, 200.0, 5.0], FITS).unwrap();
    assert_close(world.values(), &[plate[0], plate[1], 10.0], 0.0, 1e-9);
}

/// The rest wavelength cancels between two velocities.
#[test]
fn velocity_translation_without_a_rest_value() {
    let doppler = |v: f64| ((1.0 + v / C) / (1.0 - v / C)).sqrt();
    let optical = |v: f64| C * (doppler(v) - 1.0);
    let redshift = |v: f64| doppler(v) - 1.0;
    let radio = |v: f64| C * (1.0 - 1.0 / doppler(v));
    let cases: [(SpectralVariable, &dyn Fn(f64) -> f64); 3] = [
        (SpectralVariable::OpticalVelocity, &optical),
        (SpectralVariable::Redshift, &redshift),
        (SpectralVariable::RadioVelocity, &radio),
    ];
    let pixels = [0.0, 3.0, 1000.0];
    for (variable, convert) in cases {
        let mut axis = wcs("CTYPE1  = 'VELO'\nCRVAL1  = 3.0E7\nCDELT1  = 1000.0");
        axis.translate_spectral(variable).unwrap();
        let world = axis.pixel_to_world(&pixels, FITS).unwrap();
        assert_close(
            world.values(),
            &pixels.map(|p| convert(3e7 + 1e3 * p)),
            1e-10,
            0.0,
        );
        let back = axis.world_to_pixel(world.values(), FITS).unwrap();
        assert_close(back.values(), &pixels, 0.0, 1e-5);
    }
}

/// `x + 1e-4 sqrt(x)` is not defined for negative `x`.
#[test]
fn one_invalid_row_of_a_polynomial_distortion() {
    let axis = wcs("\
NAXIS   = 1
CTYPE1  = 'LINEAR'
CQDIS1  = 'Polynomial'
DQ1     = 'NAXES: 1'
DQ1     = 'AXIS.1: 1'
DQ1     = 'NTERMS: 1'
DQ1     = 'TERM.1.COEFF: 1.0E-4'
DQ1     = 'TERM.1.VAR.1: 0.5'");
    let pixels = axis.world_to_pixel(&[4.0, -4.0, 9.0], FITS).unwrap();
    assert_eq!(masks(pixels.status()), [0, 1, 0]);
    let root = |w: f64| ((-1e-4 + (1e-8 + 4.0 * w).sqrt()) / 2.0).powi(2);
    assert_close(
        &[pixels.values()[0], pixels.values()[2]],
        &[root(4.0), root(9.0)],
        0.0,
        1e-10,
    );
}

#[test]
fn celestial_system_with_a_fiducial_point() {
    // The celestial pole is at the native pole in the first two.
    for (code, native, latitude, lonpole) in [
        ("SFL", 20.0, 20.0, 0.0),
        ("TAN", 70.0, 70.0, 30.0),
        ("TAN", 70.0, 20.0, 75.0),
    ] {
        let original = wcs(&format!(
            "CTYPE1  = 'RA---{code}'
CTYPE2  = 'DEC--{code}'
CRVAL1  = 50.0
CRVAL2  = {latitude:.1}
CDELT1  = -1.0
PV1_1   = 30.0
PV1_2   = {native:.1}
LONPOLE = {lonpole:.1}"
        ));
        let pixels = [5.0, -3.0, -8.0, 2.0];
        let equatorial = original
            .pixel_to_world(&pixels, FITS)
            .unwrap()
            .into_values();
        let mut changed = original;
        changed
            .change_celestial_system(&CelestialRotation::FK5_TO_GALACTIC)
            .unwrap();
        let world = changed.pixel_to_world(&pixels, FITS).unwrap().into_values();
        for (new, old) in world.chunks(2).zip(equatorial.chunks(2)) {
            let new = [new[0].rem_euclid(360.0), new[1]];
            assert_close(&new, &galactic([old[0], old[1]]), 0.0, 1e-10);
        }
        changed
            .change_celestial_system(&CelestialRotation::GALACTIC_TO_FK5)
            .unwrap();
        let world = changed.pixel_to_world(&pixels, FITS).unwrap().into_values();
        for (new, old) in world.chunks(2).zip(equatorial.chunks(2)) {
            let turns = (new[0] - old[0]) / 360.0;
            assert_close(&[turns - turns.round(), new[1]], &[0.0, old[1]], 0.0, 1e-10);
        }
    }
}

/// GLS and NCP depend on the reference latitude, also with a suffix.
#[test]
fn celestial_system_of_aips_projections_with_sip() {
    for code in ["GLS", "NCP"] {
        let original = wcs(&format!(
            "CTYPE1  = 'RA---{code}-SIP'
CTYPE2  = 'DEC--{code}-SIP'
CRVAL1  = 64.0
CRVAL2  = 45.0
CDELT1  = -0.1
CDELT2  = 0.1
A_ORDER = 2
A_2_0   = 1E-4
B_ORDER = 2
B_0_2   = 1E-4"
        ));
        let pixels = [20.0, 5.0, -40.0, 70.0];
        let equatorial = original
            .pixel_to_world(&pixels, FITS)
            .unwrap()
            .into_values();
        let mut changed = original;
        changed
            .change_celestial_system(&CelestialRotation::FK5_TO_GALACTIC)
            .unwrap();
        let world = changed.pixel_to_world(&pixels, FITS).unwrap().into_values();
        for (new, old) in world.chunks(2).zip(equatorial.chunks(2)) {
            let new = [new[0].rem_euclid(360.0), new[1]];
            assert_close(&new, &galactic([old[0], old[1]]), 0.0, 1e-10);
        }
    }
}

#[test]
fn inverse_far_from_the_reference_of_an_undistorted_axis() {
    let cube = wcs("\
CTYPE1  = 'RA---TPV'
CTYPE2  = 'DEC--TPV'
CTYPE3  = 'FREQ'
CRPIX1  = 50.0
CRPIX2  = 50.0
CRVAL3  = 1.0E10
CD1_1   = -0.001
CD2_2   = 0.001
CD3_3   = 3.0E6
PV1_1   = 1.0
PV1_4   = 0.01
PV2_1   = 1.0
PV2_4   = 0.01");
    let pixel = [10.0, 20.0, 10_000.0];
    let world = cube.pixel_to_world(&pixel, FITS).unwrap();
    assert_close(&world.values()[2..], &[4.0e10], 1e-15, 0.0);
    let back = cube.world_to_pixel(world.values(), FITS).unwrap();
    assert_eq!(masks(back.status()), [0]);
    assert_close(back.values(), &pixel, 0.0, 1e-9);
}

/// A distortion on axis 1 and a table on axis 3: the status names the axes
/// of each row, whatever the rows before it or an earlier call contain.
#[test]
fn status_with_a_distortion_and_a_table() {
    let text = "\
CTYPE1  = 'LINEAR'
CTYPE2  = 'LINEAR'
CPDIS1  = 'Polynomial'
DP1     = 'NAXES: 1'
DP1     = 'AXIS.1: 1'
DP1     = 'NTERMS: 1'
DP1     = 'TERM.1.COEFF: 1.0E-4'
DP1     = 'TERM.1.VAR.1: 0.5'
CTYPE3  = 'WAVE-TAB'
PS3_0   = 'T'
PS3_1   = 'C'";
    let table = |_: &TableRequest| Ok::<_, Error>(TableData::new(vec![1.0, 2.0, 2.4], vec![3]));
    let cube = WcsParams::from_header_cards(&cards(text))
        .unwrap()
        .into_wcs_with_tables(table)
        .unwrap();

    let pixels = [
        [4.0, 2.0, 9.0],
        [-4.0, 2.0, 1.0],
        [4.0, 2.0, 2.0],
        [-4.0, 2.0, 1.0],
    ];
    let expected = [0b100, 0b001, 0, 0b001];
    let world = cube.pixel_to_world(pixels.as_flattened(), FITS).unwrap();
    assert_eq!(masks(world.status()), expected);
    for (pixel, status) in pixels.iter().zip(expected) {
        assert_eq!(
            masks(cube.pixel_to_world(pixel, FITS).unwrap().status()),
            [status]
        );
    }

    let world = [
        [4.0, 2.0, 50.0],
        [-4.0, 2.0, 2.0],
        [4.0, 2.0, 2.0],
        [-4.0, 2.0, 50.0],
    ];
    let expected = [0b100, 0b001, 0, 0b101];
    let pixels = cube.world_to_pixel(world.as_flattened(), FITS).unwrap();
    assert_eq!(masks(pixels.status()), expected);
    for (position, status) in world.iter().zip(expected) {
        assert_eq!(
            masks(cube.world_to_pixel(position, FITS).unwrap().status()),
            [status]
        );
    }
}

/// A latitude without a projection is a linear axis, wherever it is.
#[test]
#[ignore = "needs WCSLIB fix: wcsset(): allow for a latitude axis without a projection before the others"]
fn linear_latitude_axis_before_the_projected_pair() {
    let first = wcs("\
CTYPE1  = 'DEC'
CTYPE2  = 'RA---TAN'
CTYPE3  = 'DEC--TAN'
CRVAL2  = 50.0
CRVAL3  = 20.0");
    let last = wcs("\
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
CTYPE3  = 'DEC'
CRVAL1  = 50.0
CRVAL2  = 20.0");
    let order = [2, 0, 1].map(AxisSelector::Axis);
    let (reordered, _) = last.select_axes(&order).unwrap();

    let (sin_d, cos_d) = 20_f64.to_radians().sin_cos();
    let (x, y) = (2_f64.to_radians(), 3_f64.to_radians());
    let depth = cos_d - y * sin_d;
    let longitude = 50.0 + x.atan2(depth).to_degrees();
    let latitude = (sin_d + y * cos_d).atan2(x.hypot(depth)).to_degrees();
    for cube in [first, reordered] {
        let pixel = [5.0, 2.0, 3.0];
        let world = cube.pixel_to_world(&pixel, FITS).unwrap();
        assert_close(world.values(), &[5.0, longitude, latitude], 1e-13, 0.0);
        let back = cube.world_to_pixel(world.values(), FITS).unwrap();
        assert_close(back.values(), &pixel, 0.0, 1e-10);
    }
}
