#[path = "../examples/wcs_checks/mod.rs"]
mod wcs_checks;

use wcs_checks::{FITS, TAN, ZERO, cards, near};
use wcslib_rust::{Error, Wcs};

#[test]
fn tan_reference_and_rotation_use_pixel_centers() {
    wcs_checks::check_tan_rotation();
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
fn metadata_handles_full_length_and_empty_strings() {
    // An 80-byte FITS card has room for 68 characters inside its quotes.
    let name = "A".repeat(68);
    let header = TAN.replace("RADESYS = 'ICRS'", &format!("RADESYS = '{name}'"));
    let wcs = Wcs::from_fits_cards(&cards(&header)).unwrap();
    assert_eq!(wcs.radesys(), Some(name.as_str()));
    assert_eq!(wcs.ctype(), ["RA---TAN", "DEC--TAN"]);

    let galactic = TAN
        .replace("RA---TAN", "GLON-TAN")
        .replace("DEC--TAN", "GLAT-TAN")
        .replace("RADESYS = 'ICRS'\n", "");
    let wcs = Wcs::from_fits_cards(&cards(&galactic)).unwrap();
    assert_eq!(wcs.radesys(), None);
    assert_eq!(wcs.ctype(), ["GLON-TAN", "GLAT-TAN"]);
}

#[test]
fn bad_pixels_and_world_rows_preserve_order_across_chunks() {
    wcs_checks::check_sin_invalid_rows();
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

    for n in [0, 1, 8, 15, 16, 17, 32, 127, 128, 129, 1024, 1025, 16, 1] {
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
fn logical_cards_and_padded_header_bytes_give_the_same_wcs() {
    let logical = cards(TAN);
    let mut padded = logical.clone();
    padded.resize(2880 / 80, [b' '; 80]);
    let from_bytes = Wcs::from_header_bytes(padded.as_flattened()).unwrap();
    let with_endtime = cards(&TAN.replace("END", "ENDTIME =                  123\nEND"));
    for mut wcs in [
        Wcs::from_fits_cards(&logical).unwrap(),
        Wcs::from_fits_cards(&logical[..logical.len() - 1]).unwrap(),
        Wcs::from_fits_cards(&with_endtime).unwrap(),
        from_bytes,
    ] {
        let rows = wcs.pixel_to_world(&[[128.5, 128.5]], FITS).unwrap();
        near(rows[0].unwrap(), [83.0, 22.0]);
    }
}

#[test]
fn rejects_partial_bytes_malformed_end_and_data_after_end() {
    let logical = cards(TAN);
    let mut bytes = logical.as_flattened().to_vec();
    bytes.push(0);
    assert!(matches!(
        Wcs::from_header_bytes(&bytes),
        Err(Error::TruncatedCard(1))
    ));

    let mut nonblank = logical.clone();
    nonblank.extend([[b' '; 80], logical[1]]);
    assert!(matches!(
        Wcs::from_fits_cards(&nonblank),
        Err(Error::InvalidCard(index)) if index == logical.len() + 1
    ));

    for text in ["END     = 42", "END=42", " END", "END COMMENT"] {
        let mut malformed = logical.clone();
        *malformed.last_mut().unwrap() = cards(text)[0];
        assert!(matches!(
            Wcs::from_fits_cards(&malformed),
            Err(Error::InvalidCard(index)) if index == logical.len() - 1
        ));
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
