use wcslib_rust::{CoordinateError, Error, PixelOrigin, Wcs};

const TAN: &str = include_str!("../examples/tan.hdr");
const FITS: PixelOrigin = PixelOrigin::FitsOneBased;
const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

fn card(line: &str) -> [u8; 80] {
    let mut card = [b' '; 80];
    card[..line.len()].copy_from_slice(line.as_bytes());
    card
}

fn cards(image_header: &str) -> Vec<[u8; 80]> {
    image_header.lines().map(card).collect()
}

fn near(actual: [f64; 2], expected: [f64; 2]) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert!((a - e).abs() < 1e-10, "expected {e}, got {a}");
    }
}

#[test]
fn tan_reference_and_rotation_use_pixel_centers() {
    let rotation = concat!(
        "PC1_1   =                  0.0\n",
        "PC1_2   =                 -1.0\n",
        "PC2_1   =                  1.0\n",
        "PC2_2   =                  0.0\n",
        "END",
    );
    let header = TAN.replace("END", rotation);
    let mut wcs = Wcs::from_fits_cards(&cards(&header)).unwrap();
    assert_eq!(wcs.ctype(), ["RA---TAN", "DEC--TAN"]);
    assert_eq!(wcs.radesys(), Some("ICRS"));
    let center = wcs.pixel_to_world(&[[128.5, 128.5]], FITS).unwrap();
    near(center[0].unwrap(), [83.0, 22.0]);
    let off_center = wcs.pixel_to_world(&[[137.5, 127.5]], ZERO).unwrap();
    // The chosen PC maps this 10-pixel X offset onto +0.25 degrees of
    // projection-plane Y. The TAN angular offset is atan(Y in radians).
    let projected = [83.0, 22.0 + 0.25_f64.to_radians().atan().to_degrees()];
    near(off_center[0].unwrap(), projected);
    near(
        wcs.world_to_pixel(&[projected], ZERO).unwrap()[0].unwrap(),
        [137.5, 127.5],
    );
}

#[test]
fn reversed_celestial_axes_and_radian_units() {
    let header = "NAXIS   = 2\nCTYPE1  = 'DEC--TAN'\nCTYPE2  = 'RA---TAN'\n\
                  CRPIX1  = 64.5\nCRPIX2  = 12.5\nCRVAL1  = 0.4\nCRVAL2  = 1.2\n\
                  CUNIT1  = 'rad'\nCUNIT2  = 'rad'\nCDELT1  = 0.004\nCDELT2  = -0.002\nEND";
    let mut wcs = Wcs::from_fits_cards(&cards(header)).unwrap();
    assert_eq!(wcs.ctype(), ["RA---TAN", "DEC--TAN"]);
    let projected = [1.2_f64.to_degrees(), (0.4 + 0.004_f64.atan()).to_degrees()];
    near(
        wcs.pixel_to_world(&[[65.5, 12.5]], FITS).unwrap()[0].unwrap(),
        projected,
    );
    near(
        wcs.world_to_pixel(&[projected], FITS).unwrap()[0].unwrap(),
        [65.5, 12.5],
    );
}

#[test]
fn bad_pixels_and_world_rows_preserve_order_across_chunks() {
    let header = TAN.replace("TAN", "SIN");
    let mut wcs = Wcs::from_fits_cards(&cards(&header)).unwrap();
    let mut input = vec![[128.5, 128.5]; 2051];
    input[1023] = [f64::NAN, 1.0];
    input[1024] = [12_000.0, 128.5];
    input[2048..].fill([f64::INFINITY, 0.0]);
    let rows = wcs.pixel_to_world(&input, FITS).unwrap();
    assert_eq!(rows.len(), input.len());
    near(rows[0].unwrap(), [83.0, 22.0]);
    assert_eq!(rows[1023], Err(CoordinateError::NonFiniteInput));
    assert_eq!(
        rows[1024],
        Err(CoordinateError::InvalidCoordinate { fits_axis_mask: 3 })
    );
    near(rows[1025].unwrap(), [83.0, 22.0]);
    assert_eq!(rows[2048..], [Err(CoordinateError::NonFiniteInput); 3]);

    let world = wcs
        .world_to_pixel(&[[263.0, -22.0], [83.0, 91.0], [83.0, 22.0]], ZERO)
        .unwrap();
    assert_eq!(
        world[0],
        Err(CoordinateError::InvalidCoordinate { fits_axis_mask: 3 })
    );
    assert_eq!(world[1], Err(CoordinateError::LatitudeOutOfRange));
    near(world[2].unwrap(), [127.5, 127.5]);
    assert!(wcs.pixel_to_world(&[], ZERO).unwrap().is_empty());
}

#[test]
fn repeated_transforms_agree_across_batch_sizes() {
    let mut wcs = Wcs::from_fits_cards(&cards(TAN)).unwrap();
    let pixels: Vec<_> = (0..1030)
        .map(|i| [32.0 + f64::from(i % 160), 33.0 + f64::from(i / 160)])
        .collect();
    let world: Vec<_> = wcs
        .pixel_to_world(&pixels, ZERO)
        .unwrap()
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();

    for n in [0, 1, 8, 15, 16, 17, 32, 1024, 1025, 16, 1] {
        let coordinates = wcs.pixel_to_world(&pixels[..n], ZERO).unwrap();
        let recovered = wcs.world_to_pixel(&world[..n], ZERO).unwrap();
        assert_eq!((coordinates.len(), recovered.len()), (n, n));
        for (row, expected) in coordinates.into_iter().zip(&world) {
            near(row.unwrap(), *expected);
        }
        for (row, expected) in recovered.into_iter().zip(&pixels) {
            near(row.unwrap(), *expected);
        }
    }
}

#[test]
fn rejects_malformed_and_unsupported_headers() {
    assert!(matches!(Wcs::from_fits_cards(&[]), Err(Error::EmptyHeader)));
    let mut malformed = cards(TAN);
    malformed[1][21] = b'\n';
    assert!(matches!(
        Wcs::from_fits_cards(&malformed),
        Err(Error::InvalidCard(1))
    ));
    let malformed = TAN.replace("                128.5", "               'text'");
    assert!(matches!(
        Wcs::from_fits_cards(&cards(&malformed)),
        Err(Error::RejectedWcsCards(2))
    ));

    let out_of_scope = [
        TAN.replace(
            "NAXIS   =                    2",
            "NAXIS   =                    3",
        ),
        TAN.replace("RA---TAN", "RA").replace("DEC--TAN", "DEC"),
        TAN.replace("END", "D2IMDIS1= 'LOOKUP'\nEND"),
        TAN.replace("TAN", "TAN-SIP"),
        TAN.replace("TAN", "TPV"),
    ];
    for header in out_of_scope {
        assert!(matches!(
            Wcs::from_fits_cards(&cards(&header)),
            Err(Error::UnsupportedHeader(_))
        ));
    }
    let unknown = TAN.replace("TAN", "XYZ");
    assert!(matches!(
        Wcs::from_fits_cards(&cards(&unknown)),
        Err(Error::Library {
            operation: "wcsset",
            ..
        })
    ));
}

#[test]
fn selects_primary_wcs_even_when_an_alternate_is_present() {
    let header = TAN.replace("END", "CTYPE1A = 'GLON-CAR'\nCTYPE2A = 'GLAT-CAR'\nEND");
    let mut wcs = Wcs::from_fits_cards(&cards(&header)).unwrap();
    near(
        wcs.pixel_to_world(&[[128.5, 128.5]], FITS).unwrap()[0].unwrap(),
        [83.0, 22.0],
    );
    let alt_only = "NAXIS   = 2\nCTYPE1A = 'GLON-CAR'\nCTYPE2A = 'GLAT-CAR'\nEND";
    assert!(matches!(
        Wcs::from_fits_cards(&cards(alt_only)),
        Err(Error::NoPrimaryWcs)
    ));
}

#[test]
fn separate_handles_can_be_constructed_and_used_on_separate_threads() {
    let header = cards(TAN);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let mut wcs = Wcs::from_fits_cards(&header).unwrap();
                    let world = wcs.pixel_to_world(&[[128.5, 128.5]], FITS).unwrap();
                    near(world[0].unwrap(), [83.0, 22.0]);
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
    });
}
