use wcslib_rust::error::CoordinateError;
use wcslib_rust::header::{ParseOptions, WcsHeader};
use wcslib_rust::{CelestialWcs, PixelOrigin};

pub const TAN: &str = include_str!("../tan.hdr");
pub const ALTERNATE: &str = include_str!("../alternate.hdr");
pub const FITS: PixelOrigin = PixelOrigin::OneBased;
pub const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

fn card(text: &str) -> [u8; 80] {
    let mut card = [b' '; 80];
    card[..text.len()].copy_from_slice(text.as_bytes());
    card
}

pub fn cards(header: &str) -> Vec<[u8; 80]> {
    header.lines().map(card).collect()
}

pub fn near(actual: [f64; 2], expected: [f64; 2]) {
    for (a, e) in actual.into_iter().zip(expected) {
        assert!((a - e).abs() < 1e-10, "expected {e}, got {a}");
    }
}

/// Mask of the elements that WCSLIB rejected.
pub fn rejected(row: Result<[f64; 2], CoordinateError>) -> u32 {
    match row {
        Err(CoordinateError::InvalidCoordinate { status }) => status.bits(),
        other => panic!("expected a rejected coordinate, got {other:?}"),
    }
}

pub fn check_tan_rotation() -> [f64; 2] {
    let rotation = concat!(
        "PC1_1   =                  0.0\n",
        "PC1_2   =                 -1.0\n",
        "PC2_1   =                  1.0\n",
        "PC2_2   =                  0.0\n",
        "END",
    );
    let header = TAN.replace("END", rotation);
    let wcs = CelestialWcs::from_header_cards(&cards(&header)).unwrap();
    assert_eq!(
        [wcs.longitude_ctype(), wcs.latitude_ctype()],
        ["RA---TAN", "DEC--TAN"]
    );
    assert_eq!(wcs.radesys(), Some("ICRS"));
    let center = wcs
        .pixel_to_world(&[[128.5, 128.5]], FITS)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    near(center[0].unwrap(), [83.0, 22.0]);

    // Rotation sends an X offset onto projected Y. TAN then maps that
    // direction to a declination offset of atan(Y in radians) at fixed RA.
    let pixels: Vec<_> = (-512..=512)
        .map(|step| [127.5 + f64::from(step) / 8.0, 127.5])
        .collect();
    let world: Vec<_> = wcs
        .pixel_to_world(&pixels, ZERO)
        .unwrap()
        .rows()
        .collect::<Vec<_>>()
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();
    for (coord, pixel) in world.iter().zip(&pixels) {
        let y = (pixel[0] - 127.5) * 0.025;
        near(*coord, [83.0, 22.0 + y.to_radians().atan().to_degrees()]);
    }
    let recovered = wcs
        .world_to_pixel(&world, ZERO)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    assert_eq!(world.len(), pixels.len());
    assert_eq!(recovered.len(), pixels.len());
    for (coord, pixel) in recovered.into_iter().zip(pixels) {
        near(coord.unwrap(), pixel);
    }
    world[1024]
}

#[cfg(feature = "bundled")]
pub fn check_tan_horizon() {
    let header = "NAXIS   = 2\nCTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\n\
                  CRPIX1  = 1.0\nCRPIX2  = 1.0\nCRVAL1  = 0.0\nCRVAL2  = 0.0\nEND";
    let wcs = CelestialWcs::from_header_cards(&cards(header)).unwrap();

    // At 90° from the tangent point, the line of sight is parallel to the
    // plane. The equivalent longitudes -90° and 270° must both fail.
    let sky = [[90.0, 0.0], [-90.0, 0.0], [270.0, 0.0], [0.0, 0.0]];
    let rows = wcs
        .world_to_pixel(&sky, ZERO)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), sky.len());
    assert_eq!([0, 1, 2].map(|row| rejected(rows[row])), [0b11; 3]);
    near(rows[3].unwrap(), [0.0, 0.0]);
}

pub fn check_sin_invalid_rows() {
    let header = TAN.replace("TAN", "SIN");
    let wcs = CelestialWcs::from_header_cards(&cards(&header)).unwrap();
    let mut input = vec![[128.5, 128.5]; 2051];
    input[1023] = [f64::NAN, 1.0];
    input[1024] = [12_000.0, 128.5];
    input[1025] = [128.5, 138.5];
    input[2048..].fill([f64::INFINITY, 0.0]);
    let rows = wcs
        .pixel_to_world(&input, FITS)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), input.len());
    near(rows[0].unwrap(), [83.0, 22.0]);
    assert_eq!(rows[1023], Err(CoordinateError::NonFiniteInput));
    assert_eq!(rejected(rows[1024]), 0b11);
    let successor = [83.0, 22.0 + 0.25_f64.to_radians().asin().to_degrees()];
    near(rows[1025].unwrap(), successor);
    assert_eq!(rows[2048..], [Err(CoordinateError::NonFiniteInput); 3]);

    let slice = 1008..1136;
    let medium = wcs
        .pixel_to_world(&input[slice.clone()], FITS)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    assert_eq!(medium, rows[slice]);

    let world = wcs
        .world_to_pixel(&[[263.0, -22.0], [83.0, 91.0], [83.0, 22.0]], ZERO)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    assert_eq!(rejected(world[0]), 0b11);
    assert_eq!(world[1], Err(CoordinateError::LatitudeOutOfRange));
    near(world[2].unwrap(), [127.5, 127.5]);
    assert!(
        wcs.pixel_to_world(&[], ZERO)
            .unwrap()
            .rows()
            .collect::<Vec<_>>()
            .is_empty()
    );
}

pub fn check_alternate() {
    let header = cards(ALTERNATE);
    let header = WcsHeader::parse_cards(&header, &ParseOptions::default()).unwrap();
    let wcs = CelestialWcs::try_from(header.wcs('A').unwrap()).unwrap();
    assert_eq!(
        [wcs.longitude_ctype(), wcs.latitude_ctype()],
        ["RA---TAN", "DEC--TAN"]
    );
    assert_eq!(wcs.radesys(), Some("FK5"));
    assert_eq!(wcs.celestial_axis_indices(), [1, 0]);

    // Axis 1 steps north in the tangent plane, at constant right ascension.
    let pixels = [[64.25, 96.5], [89.25, 96.5]];
    let expected = [
        [210.0, -15.0],
        [210.0, -15.0 + 2.5_f64.to_radians().atan().to_degrees()],
    ];
    for (row, sky) in wcs
        .pixel_to_world(&pixels, FITS)
        .unwrap()
        .rows()
        .collect::<Vec<_>>()
        .into_iter()
        .zip(expected)
    {
        near(row.unwrap(), sky);
    }
    for (row, pix) in wcs
        .world_to_pixel(&expected, FITS)
        .unwrap()
        .rows()
        .collect::<Vec<_>>()
        .into_iter()
        .zip(pixels)
    {
        near(row.unwrap(), pix);
    }
}
