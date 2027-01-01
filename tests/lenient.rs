//! Reading headers that depart from the standard, and coordinates in columns.

mod common;

use common::cards;
use wcslib_rust::fix::Fixer;
use wcslib_rust::{CelestialWcs, Error, PixelOrigin, Status, Wcs};

/// Old keyword names, a unit in capitals, an old date and an invalid card.
const OLD: &str = "\
NAXIS   = 2
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
CUNIT1  = 'DEG'
CUNIT2  = 'DEG'
CRPIX1  = 50.5
CRPIX2  = 40.5
CRPIX01 = 7.0
CRVAL1  = 83.0
CRVAL2  = 22.0
CDELT1  = -0.1
CDELT2  = 0.1
PC001001= 0.8
PC001002= -0.6
PC002001= 0.6
PC002002= 0.8
RADECSYS= 'FK5'
DATE-OBS= '31/12/99'
";
const STANDARD: &str = "\
NAXIS   = 2
CTYPE1  = 'RA---TAN'
CTYPE2  = 'DEC--TAN'
CUNIT1  = 'deg'
CUNIT2  = 'deg'
CRPIX1  = 50.5
CRPIX2  = 40.5
CRVAL1  = 83.0
CRVAL2  = 22.0
CDELT1  = -0.1
CDELT2  = 0.1
PC1_1   = 0.8
PC1_2   = -0.6
PC2_1   = 0.6
PC2_2   = 0.8
RADESYS = 'FK5'
";

#[test]
fn old_image_header_is_read_as_its_standard_form() {
    let bytes = cards(OLD).concat();
    assert!(matches!(
        Wcs::from_header_bytes(&bytes),
        Err(Error::RejectedWcsCards { .. })
    ));
    let (wcs, repairs) = CelestialWcs::from_header_bytes_lenient(&bytes).unwrap();
    let standard = CelestialWcs::from_header_cards(&cards(STANDARD)).unwrap();
    for pixel in [[1.0, 1.0], [50.5, 40.5], [90.0, 3.0]] {
        assert_eq!(
            wcs.pixel_to_world_one(pixel, PixelOrigin::OneBased),
            standard.pixel_to_world_one(pixel, PixelOrigin::OneBased)
        );
    }
    assert_eq!(wcs.radesys(), Some("FK5"));

    let keywords: Vec<&str> = repairs
        .accepted
        .iter()
        .map(|card| &card.card[..8])
        .collect();
    assert_eq!(
        keywords,
        ["PC001001", "PC001002", "PC002001", "PC002002", "RADECSYS"]
    );
    assert_eq!(repairs.rejected.len(), 1);
    assert!(repairs.rejected[0].card.starts_with("CRPIX01"));
    assert!(repairs.fixes[Fixer::Unit].is_changed());
    assert!(repairs.fixes[Fixer::Date].is_changed());
    assert!(!repairs.is_empty());
    let text = repairs.to_string();
    for part in [
        "Accepted RADECSYS= 'FK5': ",
        "\nRejected CRPIX01 = 7.0: ",
        "\ndatfix: ",
        "'31/12/99' to '1999-12-31'",
        "\nunitfix: ",
        "'DEG' -> 'deg",
    ] {
        assert!(text.contains(part), "{part:?} is not in {text}");
    }
}

#[test]
fn old_spectral_header_is_read_as_its_standard_form() {
    let header = "NAXIS   = 1\nCTYPE1  = 'FELO-HEL'\nCUNIT1  = 'M/SEC'\nCRPIX1  = 1.0\n\
                  CRVAL1  = 5.0E6\nCDELT1  = 1.0E4\nRESTFREQ= 1.42040575E9";
    let standard = "NAXIS   = 1\nCTYPE1  = 'VOPT-F2W'\nCUNIT1  = 'm/s'\nCRPIX1  = 1.0\n\
                    CRVAL1  = 5.0E6\nCDELT1  = 1.0E4\nRESTFRQ = 1.42040575E9\n\
                    SPECSYS = 'BARYCENT'";
    let (wcs, repairs) = Wcs::from_header_cards_lenient(&cards(header)).unwrap();
    let standard = Wcs::from_header_cards(&cards(standard)).unwrap();
    assert_eq!(wcs.ctype(), ["VOPT-F2W"]);
    assert_eq!(wcs.specsys(), "BARYCENT");
    let pixels = [1.0, 2.0, 500.0];
    assert_eq!(
        wcs.pixel_to_world(&pixels, PixelOrigin::OneBased),
        standard.pixel_to_world(&pixels, PixelOrigin::OneBased)
    );
    assert!(repairs.fixes[Fixer::Spectral].is_changed());
    assert!(repairs.to_string().starts_with("unitfix: "));
}

#[test]
fn standard_header_needs_no_repair() {
    let (wcs, repairs) = Wcs::from_header_cards_lenient(&cards(STANDARD)).unwrap();
    assert!(repairs.is_empty(), "{repairs}");
    assert_eq!(repairs.to_string(), "No change");
    let strict = Wcs::from_header_cards(&cards(STANDARD)).unwrap();
    assert_eq!(wcs.to_header(), strict.to_header());

    let linear = "NAXIS   = 2\nCTYPE1  = 'X'\nCTYPE2  = 'Y'";
    assert!(matches!(
        CelestialWcs::from_header_cards_lenient(&cards(linear)),
        Err(Error::Unsupported(_))
    ));
}

/// Bit patterns, for values that can be NaN.
fn bits(values: &[f64]) -> Vec<u64> {
    values.iter().map(|value| value.to_bits()).collect()
}

#[test]
fn columns_equal_rows_bit_for_bit() {
    const ROWS: usize = 100_000;
    let image = Wcs::builder(2)
        .ctype(["DEC--SIN", "RA---SIN"])
        .crpix([300.0, 200.0])
        .crval([22.0, 83.0])
        .cd([0.05, 0.01, -0.02, 0.06]);
    let wcs = CelestialWcs::try_from(image.build().unwrap()).unwrap();

    // A linear congruential generator of numbers from 0 to 1.
    let mut state = 1_u64;
    let mut random = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 11) as f64 / (1_u64 << 53) as f64
    };
    // Part of the pixels is outside the hemisphere of the projection, and
    // part of the sky positions is behind it.
    let mut pixels: Vec<[f64; 2]> = (0..ROWS)
        .map(|_| [random() * 3000.0 - 1200.0, random() * 3000.0 - 1300.0])
        .collect();
    let mut sky: Vec<[f64; 2]> = (0..ROWS)
        .map(|_| [random() * 360.0, random() * 182.0 - 91.0])
        .collect();
    for rows in [&mut pixels, &mut sky] {
        rows[1500][0] = f64::NAN;
        rows[99_999][1] = f64::INFINITY;
    }

    for (inverse, rows) in [(false, &pixels), (true, &sky)] {
        for n in [0, 1, 16, 17, 128, 129, 1024, 1025, ROWS] {
            for origin in [PixelOrigin::ZeroBased, PixelOrigin::OneBased] {
                let rows = &rows[..n];
                let (a, b): (Vec<f64>, Vec<f64>) = rows.iter().map(|&[a, b]| (a, b)).unzip();
                let (mut c, mut d) = (vec![0.0; n], vec![0.0; n]);
                let mut status = vec![Status::VALID; n];
                let expected = if inverse {
                    wcs.world_to_pixel_columns(&a, &b, origin, &mut c, &mut d, &mut status)
                        .unwrap();
                    wcs.world_to_pixel(rows, origin).unwrap()
                } else {
                    wcs.pixel_to_world_columns(&a, &b, origin, &mut c, &mut d, &mut status)
                        .unwrap();
                    wcs.pixel_to_world(rows, origin).unwrap()
                };
                let (first, second): (Vec<f64>, Vec<f64>) =
                    expected.values().iter().map(|&[a, b]| (a, b)).unzip();
                assert_eq!(bits(&c), bits(&first), "{n} rows");
                assert_eq!(bits(&d), bits(&second), "{n} rows");
                assert_eq!(status, expected.status(), "{n} rows");
                if n == ROWS {
                    let valid = status.iter().filter(|status| status.is_valid()).count();
                    assert!((ROWS / 5..ROWS * 4 / 5).contains(&valid), "{valid}");
                }
            }
        }
    }

    let (short, long) = ([0.0], [0.0; 2]);
    let origin = PixelOrigin::ZeroBased;
    let (mut x, mut y, mut status) = ([0.0; 2], [0.0; 2], [Status::VALID; 2]);
    for result in [
        wcs.world_to_pixel_columns(&long, &short, origin, &mut x, &mut y, &mut status),
        wcs.world_to_pixel_columns(&long, &long, origin, &mut x[..1], &mut y, &mut status),
        wcs.pixel_to_world_columns(&long, &long, origin, &mut x, &mut y[..1], &mut status),
        wcs.pixel_to_world_columns(&long, &long, origin, &mut x, &mut y, &mut status[..1]),
    ] {
        assert!(matches!(result, Err(Error::InvalidArgument { .. })));
    }
}
