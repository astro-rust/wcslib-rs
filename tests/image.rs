//! Quantities of an image, against formulas and the plain transformations.

mod common;

use common::{cards, keyrec_cards};
use wcslib::error::{CoordinateError, Unsupported};
use wcslib::image::{ImageCorners, PixelSlice};
use wcslib::projection::BoundsChecks;
use wcslib::tabular::TableData;
use wcslib::{AxisSelector, CelestialWcs, Error, PixelOrigin, Wcs, WcsParams};

const FITS: PixelOrigin = PixelOrigin::OneBased;
const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

fn assert_near(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= tolerance, "{actual:?} and {expected:?}");
    }
}

fn tangential(cdelt: [f64; 2], crval: [f64; 2], angle: f64) -> CelestialWcs {
    let (sin, cos) = angle.to_radians().sin_cos();
    let wcs = Wcs::builder(2)
        .ctype(["RA---TAN", "DEC--TAN"])
        .cdelt(cdelt)
        .crval(crval)
        .pc([cos, -sin, sin, cos]);
    CelestialWcs::try_from(wcs.build().unwrap()).unwrap()
}

const SIP: &str = "CTYPE1  = 'RA---TAN-SIP'\nCTYPE2  = 'DEC--TAN-SIP'\nCRVAL1  = 83.0\n\
    CRVAL2  = 22.0\nCRPIX1  = 50.0\nCRPIX2  = 60.0\nCD1_1   = -0.01\nCD1_2   = 0.002\n\
    CD2_1   = 0.002\nCD2_2   = 0.01\nA_ORDER = 2\nA_2_0   = 1.0E-4\nA_1_1   = 3.0E-5\n\
    B_ORDER = 2\nB_0_2   = -2.0E-4\nB_2_0   = 1.0E-5";

#[test]
fn scales_of_the_projection_plane() {
    // A rotation keeps the scale of square pixels.
    let square = tangential([-0.1, 0.1], [10.0, 20.0], 30.0);
    assert_near(&square.pixel_scales(), &[0.1, 0.1], 1e-15);
    assert!((square.pixel_area() - 0.01).abs() < 1e-16);
    assert!(square.has_square_pixels(1e-10));
    // The columns mix the two world scales of other pixels.
    let wide = tangential([-0.3, 0.1], [10.0, 20.0], 30.0);
    let (sin, cos) = 30_f64.to_radians().sin_cos();
    let expected = [(0.3 * cos).hypot(0.1 * sin), (0.3 * sin).hypot(0.1 * cos)];
    assert_near(&wide.pixel_scales(), &expected, 1e-15);
    assert!((wide.pixel_area() - 0.03).abs() < 1e-16);
    assert!(!wide.has_square_pixels(0.1));
    let linear = wide.as_wcs().to_linear().unwrap();
    assert_near(&linear.pixel_scales(), &expected, 1e-15);

    // Equal scales, but no right angle.
    let shear = Wcs::builder(2)
        .ctype(["RA---TAN", "DEC--TAN"])
        .pc([1.0, 1e-3, 1e-3, 1.0]);
    let shear = CelestialWcs::try_from(shear.build().unwrap()).unwrap();
    assert!(!shear.has_square_pixels(1e-5));
    assert!(shear.has_square_pixels(1e-2));

    // A distortion bends the pixels, and CDELT follows the one of TPV.
    let sip = CelestialWcs::from_header_cards(&cards(SIP)).unwrap();
    assert!(!sip.has_square_pixels(1e-3));
    let header = "CTYPE1  = 'RA---TPV'\nCTYPE2  = 'DEC--TPV'\nCDELT1  = -0.5\nCDELT2  = 0.25\n\
                  PV1_1   = 1.0\nPV2_1   = 1.0";
    let tpv = Wcs::from_header_cards(&cards(header)).unwrap();
    let matrix = tpv.to_linear().unwrap().pixel_scale_matrix();
    assert_eq!(matrix, [-0.5, 0.0, 0.0, 0.25]);
}

/// The scale of a gnomonic projection at a distance `r` from its center is
/// `cos(r)^2` along the radius and `cos(r)` across.
#[test]
fn local_scales_of_a_gnomonic_projection() {
    for latitude in [20.0, 89.95, -90.0] {
        let wcs = tangential([-0.1, 0.1], [10.0, latitude], 0.0);
        let radius = (20.0 * 0.1_f64).to_radians().atan();
        let expected = [0.1 * radius.cos().powi(2), 0.1 * radius.cos()];
        let scales = wcs.pixel_scales_at([20.0, 0.0], FITS).unwrap();
        assert_near(&scales, &expected, 1e-9);
        let area = wcs.pixel_area_at([20.0, 0.0], FITS).unwrap();
        assert!((area - expected[0] * expected[1]).abs() < 1e-10, "{area}");
        // At the reference point both forms agree, also on a pole.
        let center = wcs.pixel_scales_at([0.0, 0.0], FITS).unwrap();
        assert_near(&center, &wcs.pixel_scales(), 1e-9);
    }
}

#[test]
fn derivatives_are_those_of_the_whole_transformation() {
    // With a distortion x + a x^2 the scale at x is 1 + 2 a x.
    let header = "CTYPE1  = 'RA---TAN-SIP'\nCTYPE2  = 'DEC--TAN-SIP'\nCD1_1   = -1.0E-3\n\
                  CD2_2   = 1.0E-3\nA_ORDER = 2\nB_ORDER = 2\nA_2_0   = 1.0E-3";
    let wcs = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    let scales = wcs.pixel_scales_at([100.0, 0.0], FITS).unwrap();
    assert_near(&scales, &[1.2e-3, 1e-3], 1e-7);
    // The reference point is at longitude 0: no jump by 360 degrees.
    let [lon, lat] = wcs.pixel_derivatives([0.0, 0.0], FITS).unwrap();
    assert_near(&lon, &[-1e-3, 0.0], 1e-10);
    assert_near(&lat, &[0.0, 1e-3], 1e-10);

    // Longitude times the cosine of the latitude is the length on the sky.
    let wcs = tangential([-0.1, 0.1], [0.05, 60.0], 20.0);
    let pixel = [15.0, -12.0];
    let [lon, lat] = wcs.pixel_derivatives(pixel, FITS).unwrap();
    let [_, latitude] = wcs.pixel_to_world_one(pixel, FITS).unwrap();
    let cos = latitude.to_radians().cos();
    let lengths = [0, 1].map(|axis| (lon[axis] * cos).hypot(lat[axis]));
    let scales = wcs.pixel_scales_at(pixel, FITS).unwrap();
    assert_near(&scales, &lengths, 1e-9);
    let area = ((lon[0] * lat[1] - lon[1] * lat[0]) * cos).abs();
    assert!((wcs.pixel_area_at(pixel, FITS).unwrap() - area).abs() < 1e-10);

    // The order of the FITS axes: a cube with the latitude first.
    let cube = Wcs::builder(3)
        .ctype(["DEC--TAN", "FREQ", "RA---TAN"])
        .cdelt([0.1, 2e6, -0.2])
        .build()
        .unwrap();
    let matrix = cube.pixel_derivatives(&[0.0; 3], FITS).unwrap();
    let expected = [0.1, 0.0, 0.0, 0.0, 2e6, 0.0, 0.0, 0.0, -0.2];
    for (actual, expected) in matrix.iter().zip(expected) {
        assert!((actual - expected).abs() <= 1e-8 * expected.abs().max(0.1));
    }
    let sky = cube.celestial().unwrap();
    let [lon, _] = sky.pixel_derivatives([0.0; 2], FITS).unwrap();
    assert_near(&lon, &[0.0, -0.2], 1e-8);

    // No derivative outside the projection.
    assert!(matches!(
        cube.pixel_derivatives(&[f64::NAN, 1.0, 1.0], FITS),
        Err(Error::Coordinate(CoordinateError::NonFiniteInput))
    ));
    assert!(cube.pixel_derivatives(&[1.0], FITS).is_err());

    // A pixel at the edge of a hemisphere, with its neighbor beyond: the
    // radius is 57.3 pixels.
    let header = "CTYPE1  = 'RA---SIN'\nCTYPE2  = 'DEC--SIN'";
    let wcs = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    let pixel = [57.0, 0.0];
    assert!(wcs.pixel_to_world_one(pixel, FITS).is_ok());
    for error in [
        wcs.pixel_derivatives(pixel, FITS).err(),
        wcs.pixel_scales_at(pixel, FITS).err(),
        wcs.pixel_area_at(pixel, FITS).err(),
    ] {
        assert!(matches!(
            error,
            Some(Error::Coordinate(CoordinateError::InvalidCoordinate { .. }))
        ));
    }

    // Only the longitude of a projection is a circle.
    let linear = Wcs::builder(2).ctype(["RA", "DEC"]).cdelt([400.0, 1.0]);
    let matrix = linear.build().unwrap().pixel_derivatives(&[0.0; 2], FITS);
    assert_near(&matrix.unwrap(), &[400.0, 0.0, 0.0, 1.0], 1e-9);

    // An overflow in the derivative alone.
    let wcs = Wcs::builder(1).cdelt([1e308]).build().unwrap();
    assert!(wcs.pixel_to_world_one([0.5], FITS).is_ok());
    assert_eq!(
        wcs.pixel_derivatives(&[0.0], FITS),
        Err(Error::Coordinate(CoordinateError::NonFiniteOutput))
    );
}

#[test]
fn derivatives_need_a_valid_center() -> Result<(), Error> {
    // At pixel 1.5 the index is 5. All four neighbors have a wavelength.
    let header = "CTYPE1  = 'WAVE-TAB'\nCUNIT1  = 'nm'\nCRVAL1  = 1.0\nCRPIX1  = 1.0\n\
                  CDELT1  = 8.0\nPS1_0   = 'T'\nPS1_1   = 'C'";
    let mut params = WcsParams::from_header_cards(&cards(header))?;
    let wave = [
        400.0,
        500.0,
        600.0,
        700.0,
        f64::NAN,
        900.0,
        1000.0,
        1100.0,
        1200.0,
    ];
    params.load_tables(|_| Ok(TableData::new(wave, [9])))?;
    let wcs = params.into_wcs()?;
    let neighbors = wcs.pixel_to_world(&[1.0, 1.25, 1.75, 2.0], FITS)?;
    assert_eq!(neighbors.values(), [400.0, 600.0, 1000.0, 1200.0]);
    assert_eq!(
        wcs.pixel_derivatives(&[1.5], FITS),
        Err(Error::Coordinate(CoordinateError::NonFiniteOutput))
    );
    Ok(())
}

#[test]
fn sky_derivatives_reject_latitudes_beyond_a_pole() -> Result<(), Error> {
    let sky = CelestialWcs::try_from(Wcs::builder(2).ctype(["DEC", "RA"]).build()?)?;
    // In the second case only a neighbor is beyond the pole.
    for latitude in [91.0, 89.75] {
        assert_eq!(
            sky.pixel_derivatives([latitude, 0.0], FITS),
            Err(Error::Coordinate(CoordinateError::LatitudeOutOfRange))
        );
    }
    assert_eq!(
        sky.pixel_derivatives([89.0, 0.0], FITS)?,
        [[0.0, 1.0], [1.0, 0.0]]
    );
    Ok(())
}

#[test]
fn footprint_has_four_corners() {
    let wcs = tangential([-0.1, 0.1], [0.0, 60.0], 0.0);
    for (corners, pixels) in [
        (
            ImageCorners::PixelCenters,
            [[1.0, 1.0], [1.0, 20.0], [30.0, 20.0], [30.0, 1.0]],
        ),
        (
            ImageCorners::PixelEdges,
            [[0.5, 0.5], [0.5, 20.5], [30.5, 20.5], [30.5, 0.5]],
        ),
    ] {
        let expected = wcs.pixel_to_world(&pixels, FITS).unwrap();
        assert_eq!(wcs.footprint([30, 20], corners).unwrap(), expected);
        let outline = wcs.footprint_outline([30, 20], corners, 4).unwrap();
        assert_eq!(outline.len(), 16);
        for (corner, expected) in expected.values().iter().enumerate() {
            assert_eq!(outline.values()[4 * corner], *expected);
        }
        // The middle of the side from the third to the fourth corner.
        let middle = [pixels[2][0], 0.5 * (pixels[2][1] + pixels[3][1])];
        let middle = wcs.pixel_to_world_one(middle, FITS).unwrap();
        assert_near(&outline.values()[10], &middle, 1e-12);
    }
    assert!(wcs.footprint([0, 5], ImageCorners::PixelEdges).is_err());
    for points in [0, 1_000_001, usize::MAX] {
        let outline = wcs.footprint_outline([30, 20], ImageCorners::PixelEdges, points);
        assert!(matches!(outline, Err(Error::InvalidArgument { .. })));
    }

    // Longitude first, also if it is the second FITS axis.
    let header = "CTYPE1  = 'DEC--CAR'\nCTYPE2  = 'RA---CAR'\nCRVAL2  = 20.0";
    let swapped = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    let corners = swapped
        .footprint([5, 10], ImageCorners::PixelCenters)
        .unwrap();
    assert_near(&corners.values()[1], &[30.0, 1.0], 1e-10);

    // The corners of an image of the whole sky are not on the sky.
    let header = "CTYPE1  = 'RA---AIT'\nCTYPE2  = 'DEC--AIT'\nCRPIX1  = 180.5\nCRPIX2  = 90.5";
    let sky = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    let corners = sky
        .footprint([360, 180], ImageCorners::PixelCenters)
        .unwrap();
    assert!(corners.status().iter().all(|status| !status.is_valid()));
    assert!(corners.values().as_flattened().iter().all(|x| x.is_nan()));
}

/// The sliced WCS at `p` is the original one at `start + step * (p + 0.5) - 0.5`.
fn check_slice(wcs: &Wcs, slices: &[(f64, f64)], tolerance: f64) {
    let arguments: Vec<PixelSlice> = slices
        .iter()
        .map(|&(start, step)| PixelSlice::new(start).step(step))
        .collect();
    let sliced = wcs.slice(&arguments).unwrap();
    let mut state = 7_u32;
    let mut new = Vec::new();
    let mut old = Vec::new();
    for _ in 0..50 {
        for &(start, step) in slices {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // Some pixels are before the first one.
            let pixel = f64::from(state >> 16) / 65536.0 * 4.0 - 1.0;
            new.push(pixel);
            old.push(start + step * (pixel + 0.5) - 0.5);
        }
    }
    let actual = sliced.pixel_to_world(&new, ZERO).unwrap();
    let expected = wcs.pixel_to_world(&old, ZERO).unwrap();
    assert!(expected.all_valid());
    for (actual, expected) in actual.values().iter().zip(expected.values()) {
        let limit = tolerance * expected.abs().max(1.0);
        assert!((actual - expected).abs() <= limit, "{actual} {expected}");
    }
    let back = sliced.world_to_pixel(expected.values(), ZERO).unwrap();
    assert_near(back.values(), &new, 1e-6);
}

#[test]
fn a_slice_keeps_every_position() {
    let tan = tangential([-0.1, 0.2], [83.0, 22.0], 25.0).into_wcs();
    check_slice(&tan, &[(10.0, 1.0), (-5.0, 1.0)], 1e-12);
    check_slice(&tan, &[(10.0, 2.0), (4.0, 3.0)], 1e-12);
    let mut unchecked = tan.clone();
    unchecked.set_bounds_checks(BoundsChecks::NONE);
    let slice = unchecked.slice(&[PixelSlice::new(1.0); 2]).unwrap();
    assert_eq!(slice.bounds_checks(), BoundsChecks::NONE);

    // The image type: the first pixel of the slice, longitude first.
    let image = CelestialWcs::try_from(tan).unwrap();
    let slice = image
        .slice(&[PixelSlice::new(10.0), PixelSlice::new(20.0)])
        .unwrap();
    assert_near(
        &slice.pixel_to_world_one([0.0, 0.0], ZERO).unwrap(),
        &image.pixel_to_world_one([10.0, 20.0], ZERO).unwrap(),
        1e-12,
    );

    // SIP keeps its own reference pixel, TPV works on other coordinates.
    let sip = Wcs::from_header_cards(&cards(SIP)).unwrap();
    check_slice(&sip, &[(30.0, 1.0), (45.0, 1.0)], 1e-12);
    let tpv = Wcs::from_header_cards(&keyrec_cards("TPV7.keyrec")).unwrap();
    check_slice(&tpv, &[(100.0, 2.0), (50.0, 4.0)], 1e-12);

    // A distortion record without a reference pixel, on exchanged variables.
    let header = "CTYPE1  = 'X'\nCTYPE2  = 'Y'\nCPDIS1  = 'TPD'\nDP1     = 'NAXES: 2'\n\
                  DP1     = 'AXIS.1: 2'\nDP1     = 'AXIS.2: 1'\nDP1     = 'TPD.FWD.4: 1.0E-3'";
    let records = Wcs::from_header_cards(&cards(header)).unwrap();
    check_slice(&records, &[(3.0, 1.0), (20.0, 1.0)], 1e-12);

    let cube = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCTYPE3  = 'VOPT-F2W'\n\
                CRVAL1  = 83.0\nCRVAL2  = 22.0\nCRVAL3  = 1.0E6\nCD1_1   = -0.1\nCD1_2   = 0.02\n\
                CD2_2   = 0.1\nCD3_3   = 1.0E3\nRESTFRQ = 1.42E9";
    let cube = Wcs::from_header_cards(&cards(cube)).unwrap();
    check_slice(&cube, &[(1.0, 3.0), (2.0, 1.0), (100.0, 8.0)], 1e-11);

    let table = "CTYPE1  = 'WAVE-TAB'\nCRVAL1  = 1.0\nCRPIX1  = 1.0\nPS1_0   = 'T'\nPS1_1   = 'C'";
    let mut params = WcsParams::from_header_cards(&cards(table)).unwrap();
    let values: Vec<f64> = (0..20).map(|i| f64::from(i * i)).collect();
    params
        .load_tables(|_| Ok(TableData::new(values.clone(), [20])))
        .unwrap();
    check_slice(&params.into_wcs().unwrap(), &[(4.0, 3.0)], 1e-12);
}

#[test]
fn a_slice_that_keeps_every_second_sample() {
    let wcs = Wcs::builder(1).cdelt([3.0]).build().unwrap();
    let sampled = wcs.slice(&[PixelSlice::new(10.0 - 0.5).step(2.0)]).unwrap();
    for pixel in [0.0, 1.0, 7.0] {
        let [expected] = wcs.pixel_to_world_one([10.0 + 2.0 * pixel], ZERO).unwrap();
        assert_eq!(sampled.pixel_to_world_one([pixel], ZERO), Ok([expected]));
    }
}

#[test]
fn slices_that_are_refused() {
    let sip = Wcs::from_header_cards(&cards(SIP)).unwrap();
    let binned = [PixelSlice::new(0.0).step(2.0), PixelSlice::new(0.0)];
    assert_eq!(
        sip.slice(&binned).err(),
        Some(Error::Unsupported(Unsupported::ResampledDistortion))
    );
    for slices in [
        &[PixelSlice::new(0.0)][..],
        &[PixelSlice::new(0.0), PixelSlice::new(f64::NAN)],
        &[PixelSlice::new(0.0), PixelSlice::new(0.0).step(-1.0)],
        &[PixelSlice::new(0.0), PixelSlice::new(0.0).step(0.0)],
        &[
            PixelSlice::new(0.0),
            PixelSlice::new(0.0).step(f64::INFINITY),
        ],
        &[PixelSlice::new(0.0), PixelSlice::new(0.0).step(f64::NAN)],
    ] {
        assert!(matches!(
            sip.slice(slices),
            Err(Error::InvalidArgument { .. })
        ));
    }
    // A slice of SIP is written and read again like the original.
    let slice = sip
        .slice(&[PixelSlice::new(30.0), PixelSlice::new(45.0)])
        .unwrap();
    let again = Wcs::from_header_cards(&slice.to_header().unwrap()).unwrap();
    let pixel = [12.0, 7.0];
    assert_near(
        &again.pixel_to_world_one(pixel, ZERO).unwrap(),
        &sip.pixel_to_world_one([42.0, 52.0], ZERO).unwrap(),
        1e-11,
    );
}

#[test]
fn pixels_of_another_image() {
    let first = tangential([-0.1, 0.1], [83.0, 22.0], 0.0);
    let second = tangential([-0.3, 0.2], [84.0, 21.0], 40.0);
    let pixels = [[3.0, 4.0], [f64::NAN, 1.0], [-20.0, 30.0]];
    let there = first.pixel_to_pixel(&second, &pixels, ZERO).unwrap();
    let back = second.pixel_to_pixel(&first, there.values(), ZERO).unwrap();
    for row in [0, 2] {
        let world = first.pixel_to_world_one(pixels[row], ZERO).unwrap();
        let expected = second.world_to_pixel_one(world, ZERO).unwrap();
        assert_near(&there.values()[row], &expected, 1e-12);
        assert_near(&back.values()[row], &pixels[row], 1e-9);
    }
    // The first step keeps its own flags.
    assert_eq!(common::bits(there.status()), [0, 0b01, 0]);
    assert!(there.values()[1].iter().all(|value| value.is_nan()));
    // The second image does not show the other side of the sky.
    let opposite = tangential([-0.1, 0.1], [263.0, -22.0], 0.0);
    let none = first
        .pixel_to_pixel(&opposite, &[[0.0, 0.0]], FITS)
        .unwrap();
    assert!(matches!(
        none.get(0),
        Some(Err(CoordinateError::InvalidCoordinate { status })) if status.axes().eq([0, 1])
    ));

    // A frequency of zero is no pixel of a logarithmic axis: the flag is for
    // the row, because it is not about a pixel axis of the first image.
    let image = |ctype: &str| {
        let wcs = Wcs::builder(2).ctype(["X", ctype]).crval([0.0, 10.0]);
        wcs.build().unwrap()
    };
    let pixels = image("FREQ").pixel_to_pixel(&image("FREQ-LOG"), &[1.0, -10.0], FITS);
    assert_eq!(common::bits(pixels.unwrap().status()), [0b11]);

    let reason = |other: &Wcs| match first.as_wcs().pixel_to_pixel(other, &[], FITS) {
        Err(Error::InvalidArgument { reason, .. }) => reason,
        other => panic!("{other:?}"),
    };
    let image = || Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]);
    let sky = |wcs: wcslib::WcsBuilder| CelestialWcs::try_from(wcs.build().unwrap()).unwrap();
    for (other, difference) in [
        (Wcs::builder(3), "number of axes"),
        (Wcs::builder(2).ctype(["DEC--TAN", "RA---TAN"]), "CTYPE"),
        (Wcs::builder(2).ctype(["GLON-TAN", "GLAT-TAN"]), "CTYPE"),
        (image().radesys("FK5"), "RADESYS"),
    ] {
        assert!(reason(&other.build().unwrap()).contains(difference));
    }
    let fk5 = |equinox| image().radesys("FK5").equinox(equinox).build().unwrap();
    let error = fk5(2000.0).pixel_to_pixel(&fk5(1975.0), &[], FITS);
    assert!(error.unwrap_err().to_string().contains("EQUINOX"));

    // The sky form names the celestial system before its keywords.
    let refusal = |a: &CelestialWcs, b: &CelestialWcs| {
        let error = a.pixel_to_pixel(b, &[], FITS).unwrap_err();
        error.to_string()
    };
    let galactic = sky(Wcs::builder(2).ctype(["GLON-TAN", "GLAT-TAN"]));
    assert!(refusal(&galactic, &first).contains("CTYPE"));
    assert!(refusal(&first, &galactic).contains("CTYPE"));
    for axes in [["ELON-TAN", "ELAT-TAN"], ["HLON-TAN", "HLAT-TAN"]] {
        let ecliptic = |radesys, equinox| {
            let wcs = Wcs::builder(2).ctype(axes);
            sky(wcs.radesys(radesys).equinox(equinox))
        };
        let fk5 = ecliptic("FK5", 2000.0);
        assert!(refusal(&fk5, &ecliptic("FK4", 2000.0)).contains("RADESYS"));
        assert!(refusal(&fk5, &ecliptic("FK5", 1975.0)).contains("EQUINOX"));
    }
    // ICRS has no equinox, also if a header gives one.
    let icrs = sky(image().radesys("ICRS").equinox(1975.0));
    assert!(first.pixel_to_pixel(&icrs, &[], FITS).is_ok());

    let dose = |ctype: &str, unit: &str| {
        let wcs = Wcs::builder(1).ctype([ctype]).cunit([unit]);
        wcs.build().unwrap()
    };
    let refusal = |other: &Wcs| {
        let result = dose("DOSE", "Gy").pixel_to_pixel(other, &[], FITS);
        result.unwrap_err().to_string()
    };
    assert!(refusal(&dose("DOSE", "s")).contains("CUNIT"));
    assert!(refusal(&dose("DOOR", "Gy")).contains("CTYPE"));
    // The algorithm is no part of the name.
    let logarithmic = Wcs::builder(1).ctype(["DOS--LOG"]).crval([1.0]);
    let result = dose("DOS", "").pixel_to_pixel(&logarithmic.build().unwrap(), &[], FITS);
    assert!(result.is_ok(), "{result:?}");
}

#[test]
fn correlated_axes() {
    let rotated = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'FREQ'\nCTYPE3  = 'DEC--TAN'\nCTYPE4  = 'STOKES'\n\
                   PC1_3   = 0.2\nPC2_4   = 0.1";
    let cube = Wcs::from_header_cards(&cards(rotated)).unwrap();
    let (x, o) = (true, false);
    assert_eq!(
        cube.axis_correlation(),
        [x, o, x, o, o, x, o, x, x, o, x, o, o, o, o, x]
    );
    let (sky, _) = cube.select_axes(&[AxisSelector::Celestial]).unwrap();
    assert_eq!(sky.axis_correlation(), [true; 4]);
    let sip = Wcs::from_header_cards(&cards(SIP)).unwrap();
    assert_eq!(sip.axis_correlation(), [true; 4]);

    let header = "CTYPE1  = 'X'\nCTYPE2  = 'Y'\nCPDIS1  = 'TPD'\nDP1     = 'NAXES: 2'\n\
                  DP1     = 'TPD.FWD.2: 1.0E-3'";
    let linear = Wcs::from_header_cards(&cards(header)).unwrap();
    assert_eq!(linear.axis_correlation(), [true; 4]);

    // One element above the diagonal, and the faces of a cube.
    let wcs = Wcs::from_header_cards(&cards(
        "CTYPE1  = 'X'\nCTYPE2  = 'Y'\nCTYPE3  = 'Z'\nPC1_3   = 0.5",
    ));
    assert_eq!(wcs.unwrap().axis_correlation(), [x, o, x, o, x, o, o, o, x]);
    let wcs = Wcs::from_header_cards(&cards(
        "CTYPE1  = 'RA---TSC'\nCTYPE2  = 'FREQ'\nCTYPE3  = 'DEC--TSC'\nCTYPE4  = 'CUBEFACE'",
    ));
    let header = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCTYPE3  = 'FREQ'\nPC1_3   = 0.5";
    let tilted = Wcs::from_header_cards(&cards(header)).unwrap();
    assert_eq!(tilted.axis_correlation(), [x, x, x, x, x, x, o, o, x]);
    let (sky, frequency) = ([x, o, x, x], [o, x, o, o]);
    assert_eq!(
        wcs.unwrap().axis_correlation(),
        [sky, frequency, sky, sky].concat()
    );

    // Two axes of one table, next to an axis of another one.
    let tables = "CTYPE1  = 'AAAA-TAB'\nCTYPE2  = 'BBBB-TAB'\nCTYPE3  = 'CCCC-TAB'\n\
                  PS1_0   = 'T'\nPS1_1   = 'C'\nPV1_3   = 1\nPS2_0   = 'U'\nPS2_1   = 'C'\n\
                  PS3_0   = 'T'\nPS3_1   = 'C'\nPV3_3   = 2";
    let mut params = WcsParams::from_header_cards(&cards(tables)).unwrap();
    params
        .load_tables(|request| {
            let axes = request.dimensions - 1;
            let shape: Vec<usize> = [axes].into_iter().chain(vec![2; axes]).collect();
            Ok(TableData::new(
                (0..axes << axes).map(|i| i as f64).collect::<Vec<_>>(),
                shape,
            ))
        })
        .unwrap();
    let wcs = params.into_wcs().unwrap();
    assert_eq!(wcs.axis_correlation(), [x, o, x, o, x, o, x, o, x]);
}

/// The same image with other keywords: arcseconds and a rotation angle.
#[test]
fn keywords_of_the_matrix_make_no_difference() {
    let header = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCUNIT1  = 'arcsec'\nCUNIT2  = 'arcsec'\n\
                  CRVAL1  = 36000.0\nCRVAL2  = 72000.0\nCDELT1  = -360.0\nCDELT2  = 720.0\nCROTA2  = 30.0";
    let wcs = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    let (sin, cos) = 30_f64.to_radians().sin_cos();
    let expected = [(0.1 * cos).hypot(0.1 * sin), 0.2];
    assert_near(&wcs.pixel_scales(), &expected, 1e-14);
    let linear = wcs.as_wcs().to_linear().unwrap();
    assert_near(&linear.pixel_scales(), &expected, 1e-14);
    assert_near(
        &wcs.pixel_scales_at([0.0; 2], FITS).unwrap(),
        &expected,
        1e-9,
    );
    check_slice(wcs.as_wcs(), &[(5.0, 3.0), (7.0, 2.0)], 1e-12);
    check_slice(wcs.as_wcs(), &[(5.0, 1.0), (7.0, 1.0)], 1e-12);

    // Without RADESYS, the system is the default one of the standard.
    let given = CelestialWcs::from_header_cards(&cards(&format!("{header}\nRADESYS = 'ICRS'")));
    let pixels = wcs
        .pixel_to_pixel(&given.unwrap(), &[[3.0, 4.0]], FITS)
        .unwrap();
    assert_near(&pixels.values()[0], &[3.0, 4.0], 1e-9);
}

#[test]
fn slices_of_the_distortions_of_wcslib() {
    for file in [
        "DSS.keyrec",
        "SIP.keyrec",
        "TPV7.keyrec",
        "TNX.keyrec",
        "ZPX.keyrec",
    ] {
        let wcs = Wcs::from_header_cards(&keyrec_cards(file)).unwrap();
        let naxis = wcs.naxis();
        let slices = [(25.0, 1.0), (-11.5, 1.0), (1.0, 1.0), (2.0, 1.0)];
        check_slice(&wcs, &slices[..naxis], 1e-11);
    }
}
