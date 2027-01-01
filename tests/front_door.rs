//! The common tasks, as short as a user can write them.

mod common;

use common::{cards, keyrec_cards};
use wcslib_rust::{
    CelestialWcs, CoordinateError, Error, PixelOrigin, PsCard, PvCard, Wcs, WcsParams,
};

const FITS: PixelOrigin = PixelOrigin::FitsOneBased;
const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

fn assert_near(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= tolerance, "expected {e}, got {a}");
    }
}

#[test]
fn one_pixel_to_the_sky_and_back() -> Result<(), Error> {
    let bytes = cards(include_str!("../examples/tan.hdr")).concat();

    let wcs = CelestialWcs::from_header_bytes(&bytes)?;
    let [ra, dec] = wcs.pixel_to_world_one([127.5, 127.5], ZERO)?;
    let [x, y] = wcs.world_to_pixel_one([ra, dec], ZERO)?;

    assert_near(&[ra, dec, x, y], &[83.0, 22.0, 127.5, 127.5], 1e-10);
    // A row of a batch works with the error of this crate too.
    let [ra, _] = wcs.pixel_to_world(&[[127.5, 127.5]], ZERO)?[0]?;
    assert_near(&[ra], &[83.0], 1e-10);
    Ok(())
}

#[test]
fn a_wcs_built_by_hand() -> Result<(), Error> {
    let wcs = Wcs::builder(2)
        .ctype(["RA---TAN", "DEC--TAN"])
        .crpix([512.5, 512.5])
        .crval([83.63, 22.01])
        .cdelt([-0.01, 0.01])
        .build()?;

    let [ra, dec] = wcs.pixel_to_world_one([512.5, 612.5], FITS)?;
    // North on the meridian, TAN has an offset of atan(1 degree).
    let north = 1_f64.to_radians().atan().to_degrees();
    assert_near(&[ra, dec], &[83.63, 22.01 + north], 1e-10);
    assert_eq!(
        wcs.to_string(),
        "Axis 1: CTYPE 'RA---TAN' CUNIT 'deg' CRPIX 512.5 CRVAL 83.63 CDELT -0.01\n\
         Axis 2: CTYPE 'DEC--TAN' CUNIT 'deg' CRPIX 512.5 CRVAL 22.01 CDELT 0.01"
    );
    Ok(())
}

#[test]
fn an_image_with_a_sip_distortion() -> Result<(), Error> {
    let header = "NAXIS   = 2\nCTYPE1  = 'RA---TAN-SIP'\nCTYPE2  = 'DEC--TAN-SIP'\n\
                  CRPIX1  = 101.0\nCRPIX2  = 101.0\nCRVAL1  = 83.0\nCRVAL2  = 22.0\n\
                  CD1_1   = -0.01\nCD2_2   = 0.01\n\
                  A_ORDER = 2\nB_ORDER = 2\nB_0_2   = 1.0E-4";
    let bytes = cards(header).concat();

    let wcs = CelestialWcs::from_header_bytes(&bytes)?;
    let [ra, dec] = wcs.pixel_to_world_one([100.0, 200.0], ZERO)?;

    // 100 pixels up, and 1e-4 * 100^2 = 1 pixel of distortion.
    let north = 1.01_f64.to_radians().atan().to_degrees();
    assert_near(&[ra, dec], &[83.0, 22.0 + north], 1e-10);
    let pixel = wcs.world_to_pixel_one([ra, dec], ZERO)?;
    assert_near(&pixel, &[100.0, 200.0], 1e-8);
    Ok(())
}

/// The header of an image from the cards of a cube: without the cards that
/// name an axis above 2, and with the sky axes in either order.
fn image(cards: &[[u8; 80]], swap: bool) -> Vec<[u8; 80]> {
    const AXIS_KEYS: [&str; 4] = ["CTYPE", "CRVAL", "CD", "PV"];
    let mut image = Vec::new();
    for card in cards {
        let text = str::from_utf8(card).unwrap();
        if text.starts_with("NAXIS ") {
            image.extend(common::cards("NAXIS   = 2"));
            continue;
        }
        let root = text.find(|c: char| c.is_ascii_digit() || c == ' ').unwrap();
        let is_axis = AXIS_KEYS.contains(&&text[..root]);
        let has_number = is_axis || ["NAXIS", "CRPIX", "CUNIT", "CDELT"].contains(&&text[..root]);
        if has_number && matches!(card[root], b'3' | b'4') {
            continue;
        }
        let mut card = *card;
        if swap && is_axis && card[root].is_ascii_digit() {
            // The world axis is the first number of all these keywords.
            card[root] = b'1' + b'2' - card[root];
        }
        image.push(card);
    }
    image
}

/// The typed image agrees with the general WCS, for distortions before (SIP)
/// and after (TPV) the matrix and for both orders of the sky axes.
#[test]
fn distorted_images_agree_with_the_general_wcs() {
    for (name, corner) in [("SIP.keyrec", 256.0), ("TPV7.keyrec", 8192.0)] {
        let header = keyrec_cards(name);
        for swap in [false, true] {
            let header = image(&header, swap);
            let wcs = Wcs::from_fits_cards(&header).unwrap();
            let sky = CelestialWcs::from_fits_cards(&header).unwrap();
            let axes = sky.celestial_axis_indices();
            assert_eq!(axes, if swap { [1, 0] } else { [0, 1] }, "{name}");
            assert!(sky.longitude_ctype().starts_with("RA---TAN"), "{name}");

            let pixels: Vec<[f64; 2]> = (0..400)
                .map(|i| [i % 20, i / 20].map(|step| 1.0 + f64::from(step) / 19.0 * corner))
                .collect();
            let world = wcs.pixel_to_world(pixels.as_flattened(), FITS).unwrap();
            let rows = sky.pixel_to_world(&pixels, FITS).unwrap();
            let sky_rows: Vec<[f64; 2]> = rows.into_iter().map(Result::unwrap).collect();
            for (general, row) in world.rows().zip(&sky_rows) {
                assert_eq!(&axes.map(|axis| general.unwrap()[axis]), row, "{name}");
            }

            let back = wcs.world_to_pixel(&world.coords, FITS).unwrap();
            let rows = sky.world_to_pixel(&sky_rows, FITS).unwrap();
            for ((general, row), pixel) in back.rows().zip(rows).zip(&pixels) {
                assert_eq!(general.unwrap(), row.unwrap(), "{name}");
                assert_near(general.unwrap(), pixel, 1e-6);
            }

            let one = sky.pixel_to_world_one(pixels[27], FITS).unwrap();
            assert_eq!(one, sky_rows[27], "{name}");
            let one = sky.world_to_pixel_one(one, FITS).unwrap();
            assert_near(&one, &pixels[27], 1e-6);
        }
    }
}

#[test]
fn one_invalid_point_is_an_error() {
    let wcs = Wcs::builder(2)
        .ctype(["DEC--SIN", "RA---SIN"])
        .crval([22.0, 83.0])
        .build()
        .unwrap();
    let invalid = |fits_axis_mask| {
        Err(Error::Coordinate(CoordinateError::InvalidCoordinate {
            fits_axis_mask,
        }))
    };
    assert_eq!(wcs.pixel_to_world_one([90.0, 0.0], FITS), invalid(3));
    assert_eq!(wcs.pixel_to_world_one([0.0, f64::NAN], FITS), invalid(2));
    for result in [
        wcs.pixel_to_world_one([0.0; 3], FITS).err(),
        wcs.world_to_pixel_one([0.0; 1], FITS).err(),
        wcs.world_to_pixel_one([], FITS).err(),
    ] {
        assert!(matches!(result, Some(Error::InvalidArgument(_))));
    }

    // The same errors as in the rows of a batch.
    let sky = CelestialWcs::try_from(wcs).unwrap();
    for world in [[83.0, 91.0], [f64::NAN, 0.0], [263.0, -22.0], [83.0, 22.0]] {
        let row = sky.world_to_pixel(&[world], ZERO).unwrap()[0];
        assert_eq!(
            sky.world_to_pixel_one(world, ZERO),
            row.map_err(Error::from)
        );
    }
}

#[test]
fn celestial_wcs_takes_any_longitude_and_latitude() {
    let build = |ctype: [&str; 2]| Wcs::builder(2).ctype(ctype).build().unwrap().try_into();
    let linear: CelestialWcs = build(["GLAT", "GLON"]).unwrap();
    assert_eq!(
        linear.pixel_to_world_one([2.0, 30.0], FITS),
        Ok([30.0, 2.0])
    );
    for ctype in [["FREQ", "STOKES"], ["RA", "FREQ"]] {
        let result: Result<CelestialWcs, Error> = build(ctype);
        assert!(matches!(result, Err(Error::UnsupportedHeader(_))));
    }
    let cube = Wcs::builder(3).ctype(["RA---TAN", "DEC--TAN", "FREQ"]);
    assert!(CelestialWcs::try_from(cube.build().unwrap()).is_err());
}

#[test]
fn builder_sets_every_keyword_and_keeps_the_first_error() {
    let pv = PvCard {
        axis: 2,
        index: 1,
        value: 45.0,
    };
    let ps = PsCard {
        axis: 1,
        index: 0,
        value: "text".to_owned(),
    };
    let params = Wcs::builder(2)
        .ctype(vec!["RA---COP".to_owned(), "DEC--COP".to_owned()])
        .cunit(["deg", "deg"])
        .pc([1.0, 0.0, 0.0, 2.0])
        .lonpole(170.0)
        .latpole(80.0)
        .pv([pv])
        .ps([ps.clone()])
        .radesys("FK5")
        .equinox(2000.0)
        .restfrq(1.4e9)
        .restwav(0.21)
        .specsys("LSRK")
        .alternate('B')
        .name("sky");
    let set: WcsParams = params.clone().into_params().unwrap();
    assert_eq!(set.ctype(), ["RA---COP", "DEC--COP"]);
    assert_eq!(set.cunit(), ["deg", "deg"]);
    assert_eq!(set.pc(), [1.0, 0.0, 0.0, 2.0]);
    assert_eq!([set.lonpole(), set.equinox()], [Some(170.0), Some(2000.0)]);
    assert_eq!([set.restfrq(), set.restwav()], [1.4e9, 0.21]);
    assert_eq!(set.latpole(), 80.0);
    assert_eq!((set.pv(), set.ps()), (vec![pv], vec![ps]));
    assert_eq!(
        [set.radesys(), set.specsys(), set.wcsname()],
        ["FK5", "LSRK", "sky"]
    );
    assert_eq!(set.alternate_key(), 'B');

    let set = params.clone().cd([1.0, 0.0, 0.0, 1.0]).into_params();
    assert_eq!(set.unwrap().cd(), Some(&[1.0, 0.0, 0.0, 1.0][..]));
    let set = params.clone().crota([0.0, 30.0]).into_params();
    assert_eq!(set.unwrap().crota(), Some(&[0.0, 30.0][..]));

    let error = params.crval([1.0]).alternate('b').build().unwrap_err();
    assert_eq!(
        error,
        Error::InvalidArgument("`crval` needs one value per axis")
    );
    assert!(matches!(
        Wcs::builder(0).crval([1.0]).build(),
        Err(Error::InvalidArgument(_))
    ));
}

#[test]
fn display_aligns_the_values_of_the_axes() {
    let wcs = Wcs::builder(3)
        .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
        .cunit(["deg", "deg", "GHz"])
        .crpix([1.0, 1.0, 64.5])
        .crval([83.5, -22.0, 1.5])
        .cdelt([-0.5, 0.5, 0.001])
        .build()
        .unwrap();
    assert_eq!(
        wcs.to_string(),
        "\
Axis 1: CTYPE 'RA---TAN' CUNIT 'deg' CRPIX 1    CRVAL 83.5       CDELT -0.5
Axis 2: CTYPE 'DEC--TAN' CUNIT 'deg' CRPIX 1    CRVAL -22        CDELT 0.5
Axis 3: CTYPE 'FREQ'     CUNIT 'Hz'  CRPIX 64.5 CRVAL 1500000000 CDELT 1000000"
    );
}
