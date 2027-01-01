#[path = "../examples/wcs_checks/mod.rs"]
mod wcs_checks;

use wcs_checks::{ALTERNATE, FITS, TAN, ZERO, cards, near};
use wcslib_rust::error::{CoordinateError, LibraryError, Unsupported};
use wcslib_rust::header::{ParseOptions, WcsHeader};
use wcslib_rust::{CelestialWcs, Error};

#[test]
fn tan_reference_and_rotation_use_pixel_centers() {
    wcs_checks::check_tan_rotation();
}

#[cfg(feature = "bundled")]
#[test]
fn tan_horizon_flags_both_axes_and_preserves_the_next_row() {
    wcs_checks::check_tan_horizon();
}

#[test]
fn reversed_celestial_axes_and_radian_units() {
    let header = "NAXIS   = 2\nCTYPE1  = 'DEC--TAN'\nCTYPE2  = 'RA---TAN'\n\
                  CRPIX1  = 64.5\nCRPIX2  = 12.5\nCRVAL1  = 0.4\nCRVAL2  = 1.2\n\
                  CUNIT1  = 'rad'\nCUNIT2  = 'rad'\nCDELT1  = 0.004\nCDELT2  = -0.002\nEND";
    let wcs = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    assert_eq!(
        [wcs.longitude_ctype(), wcs.latitude_ctype()],
        ["RA---TAN", "DEC--TAN"]
    );
    assert_eq!(wcs.celestial_axis_indices(), [1, 0]);
    let projected = [1.2_f64.to_degrees(), (0.4 + 0.004_f64.atan()).to_degrees()];
    near(
        wcs.pixel_to_world(&[[65.5, 12.5]], FITS)
            .unwrap()
            .rows()
            .collect::<Vec<_>>()[0]
            .unwrap(),
        projected,
    );
    // A finite sky position behind the TAN plane reaches WCSLIB. The
    // coupled projection flags both input world elements.
    let opposite = [projected[0] + 180.0, -projected[1]];
    let rows = wcs
        .world_to_pixel(&[projected, opposite], FITS)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    near(rows[0].unwrap(), [65.5, 12.5]);
    assert_eq!(wcs_checks::rejected(rows[1]), 0b11);
}

#[test]
fn rotated_arc_with_reversed_axes_matches_spherical_offsets() {
    let header = "NAXIS   = 2\nCTYPE1  = 'DEC--ARC'\nCTYPE2  = 'RA---ARC'\n\
                  CRPIX1  = 17.25\nCRPIX2  = 20.75\nCRVAL1  = 25.0\nCRVAL2  = 359.8\n\
                  CD1_1   = 0.10\nCD1_2   = 0.06\nCD2_1   = -0.04\nCD2_2   = 0.15\n\
                  RADESYS = 'ICRS'\nLONPOLE = 180.0\nEND";
    let wcs = CelestialWcs::from_header_cards(&cards(header)).unwrap();
    assert_eq!(wcs.celestial_axis_indices(), [1, 0]);
    let offsets = [[4.0, 7.0], [-6.0, 1.0], [1.0, -5.0]];
    let (sin_lat0, cos_lat0) = 25.0_f64.to_radians().sin_cos();
    let sky = offsets.map(|[dx, dy]| {
        let east = -0.04 * dx + 0.15 * dy;
        let north = 0.10 * dx + 0.06 * dy;
        // ARC maps distance in the plane directly to great-circle separation.
        // Compute the sky destination from that separation and the bearing.
        let distance = f64::hypot(east, north);
        let (sin_r, cos_r) = distance.to_radians().sin_cos();
        let sin_lat = sin_lat0 * cos_r + cos_lat0 * sin_r * north / distance;
        let delta_lon = (cos_lat0 * sin_r * east / distance).atan2(cos_r - sin_lat0 * sin_lat);
        [
            (359.8 + delta_lon.to_degrees()).rem_euclid(360.0),
            sin_lat.asin().to_degrees(),
        ]
    });
    for (origin, shift) in [(FITS, 0.0), (ZERO, 1.0)] {
        let pixels = offsets.map(|[dx, dy]| [17.25 + dx - shift, 20.75 + dy - shift]);
        for (row, [lon, lat]) in wcs
            .pixel_to_world(&pixels, origin)
            .unwrap()
            .rows()
            .collect::<Vec<_>>()
            .into_iter()
            .zip(sky)
        {
            let [actual_lon, actual_lat] = row.unwrap();
            let delta = (actual_lon - lon + 180.0).rem_euclid(360.0) - 180.0;
            near([delta, actual_lat], [0.0, lat]);
        }
        for (row, expected) in wcs
            .world_to_pixel(&sky, origin)
            .unwrap()
            .rows()
            .collect::<Vec<_>>()
            .into_iter()
            .zip(pixels)
        {
            near(row.unwrap(), expected);
        }
    }
}

#[test]
fn metadata_handles_full_length_and_empty_strings() {
    // An 80-byte FITS card has room for 68 characters inside its quotes.
    let name = "A".repeat(68);
    let header = TAN.replace("RADESYS = 'ICRS'", &format!("RADESYS = '{name}'"));
    let wcs = CelestialWcs::from_header_cards(&cards(&header)).unwrap();
    assert_eq!(wcs.radesys(), Some(name.as_str()));
    assert_eq!(
        [wcs.longitude_ctype(), wcs.latitude_ctype()],
        ["RA---TAN", "DEC--TAN"]
    );

    let galactic = TAN
        .replace("RA---TAN", "GLON-TAN")
        .replace("DEC--TAN", "GLAT-TAN")
        .replace("RADESYS = 'ICRS'\n", "");
    let wcs = CelestialWcs::from_header_cards(&cards(&galactic)).unwrap();
    assert_eq!(wcs.radesys(), None);
    assert_eq!(
        [wcs.longitude_ctype(), wcs.latitude_ctype()],
        ["GLON-TAN", "GLAT-TAN"]
    );
    assert_eq!(wcs.celestial_axis_indices(), [0, 1]);
}

#[test]
fn bad_pixels_and_world_rows_preserve_order_across_chunks() {
    wcs_checks::check_sin_invalid_rows();
}

#[test]
fn repeated_transforms_agree_across_batch_sizes() {
    let wcs = CelestialWcs::from_header_cards(&cards(TAN)).unwrap();
    let pixels: Vec<_> = (0..1030)
        .map(|i| [32.0 + f64::from(i % 160), 33.0 + f64::from(i / 160)])
        .collect();
    let world: Vec<_> = wcs
        .pixel_to_world(&pixels, ZERO)
        .unwrap()
        .rows()
        .collect::<Vec<_>>()
        .into_iter()
        .collect::<Result<_, _>>()
        .unwrap();

    for n in [0, 1, 8, 15, 16, 17, 32, 127, 128, 129, 1024, 1025, 16, 1] {
        let coordinates = wcs
            .pixel_to_world(&pixels[..n], ZERO)
            .unwrap()
            .rows()
            .collect::<Vec<_>>();
        let recovered = wcs
            .world_to_pixel(&world[..n], ZERO)
            .unwrap()
            .rows()
            .collect::<Vec<_>>();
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
    let from_bytes = CelestialWcs::from_header_bytes(padded.as_flattened()).unwrap();
    let with_endtime = cards(&TAN.replace("END", "ENDTIME =                  123\nEND"));
    for wcs in [
        CelestialWcs::from_header_cards(&logical).unwrap(),
        CelestialWcs::from_header_cards(&logical[..logical.len() - 1]).unwrap(),
        CelestialWcs::from_header_cards(&with_endtime).unwrap(),
        from_bytes,
    ] {
        let rows = wcs
            .pixel_to_world(&[[128.5, 128.5]], FITS)
            .unwrap()
            .rows()
            .collect::<Vec<_>>();
        near(rows[0].unwrap(), [83.0, 22.0]);
    }
}

#[test]
fn rejects_partial_bytes_malformed_end_and_data_after_end() {
    let logical = cards(TAN);
    let mut bytes = logical.as_flattened().to_vec();
    bytes.push(0);
    assert!(matches!(
        CelestialWcs::from_header_bytes(&bytes),
        Err(Error::TruncatedCard(1))
    ));

    let mut nonblank = logical.clone();
    nonblank.extend([[b' '; 80], logical[1]]);
    assert!(matches!(
        CelestialWcs::from_header_cards(&nonblank),
        Err(Error::InvalidCard(index)) if index == logical.len() + 1
    ));

    for text in ["END     = 42", "END=42", " END", "END COMMENT"] {
        let mut malformed = logical.clone();
        *malformed.last_mut().unwrap() = cards(text)[0];
        assert!(matches!(
            CelestialWcs::from_header_cards(&malformed),
            Err(Error::InvalidCard(index)) if index == logical.len() - 1
        ));
    }
}

fn alternate(header: &[[u8; 80]], key: char) -> Result<CelestialWcs, Error> {
    WcsHeader::parse_cards(header, &ParseOptions::default())?
        .wcs(key)?
        .try_into()
}

fn header_error(header: &str) -> Error {
    CelestialWcs::from_header_cards(&cards(header)).expect_err("header should be refused")
}

#[test]
fn accepts_an_image_extension() {
    let image = TAN
        .replace("SIMPLE  =                    T", "XTENSION= 'IMAGE   '")
        .replace("CTYPE1", "PCOUNT  = 0\nGCOUNT  = 1\nCTYPE1");
    let wcs = CelestialWcs::from_header_bytes(cards(&image).as_flattened()).unwrap();
    near(
        wcs.pixel_to_world(&[[128.5, 128.5]], FITS)
            .unwrap()
            .rows()
            .collect::<Vec<_>>()[0]
            .unwrap(),
        [83.0, 22.0],
    );
}

#[test]
fn refuses_a_third_image_or_wcs_axis() {
    let cube = TAN
        .replace(
            "NAXIS   =                    2",
            "NAXIS   =                    3",
        )
        .replace("CTYPE1", "NAXIS3  = 16\nCTYPE1");
    // A header can imply a third WCS axis even for a two-axis image.
    let spectral = TAN.replace(
        "END",
        "CTYPE3  = 'FREQ'\nCUNIT3  = 'Hz'\nCRVAL3  = 1.4E9\nCDELT3  = 1E6\nEND",
    );
    for header in [cube, spectral] {
        assert!(matches!(
            header_error(&header),
            Error::Unsupported(Unsupported::NotTwoAxes)
        ));
    }
}

#[test]
fn refuses_tabular_coordinates_and_lookup_distortions() {
    // Without the PS cards, WCSLIB cannot identify the coordinate table.
    let malformed = header_error(&TAN.replace("TAN", "TAB"));
    assert!(matches!(
        malformed,
        Error::Library(LibraryError {
            function: "wcspih",
            kind: wcslib_rust::error::ErrorKind::InvalidTable,
            ..
        })
    ));

    let tabular = TAN.replace("TAN", "TAB").replace(
        "END",
        concat!(
            "PS1_0   = 'WCS-TAB'\nPS2_0   = 'WCS-TAB'\n",
            "PS1_1   = 'COORDS'\nPS2_1   = 'COORDS'\n",
            "PV1_3   = 1\nPV2_3   = 2\nEND",
        ),
    );
    assert!(matches!(
        header_error(&tabular),
        Error::Unsupported(Unsupported::TabularAxes)
    ));

    for header in [
        TAN.replace("END", "CPDIS1  = 'LOOKUP'\nEND"),
        TAN.replace("END", "D2IMDIS1= 'LOOKUP'\nEND"),
    ] {
        assert!(matches!(
            header_error(&header),
            Error::Unsupported(Unsupported::LookupDistortion)
        ));
    }
}

#[test]
fn malformed_header_errors_identify_the_card_or_library_call() {
    assert!(matches!(
        CelestialWcs::from_header_cards(&[]),
        Err(Error::EmptyHeader)
    ));
    let mut malformed = cards(TAN);
    malformed[1][21] = b'\n';
    let error = CelestialWcs::from_header_cards(&malformed).err().unwrap();
    assert_eq!(error, Error::InvalidCard(1));
    assert!(error.to_string().contains("index 1"));

    let malformed = TAN.replace("                128.5", "               'text'");
    assert!(matches!(
        header_error(&malformed),
        Error::RejectedWcsCards { count: 2, .. }
    ));

    let linear = TAN.replace("RA---TAN", "X").replace("DEC--TAN", "Y");
    assert!(matches!(header_error(&linear), Error::Unsupported(_)));

    let error = header_error(&TAN.replace("TAN", "XYZ"));
    let Error::Library(LibraryError {
        function: "wcsset",
        status,
        ref message,
        ..
    }) = error
    else {
        panic!("expected failed WCS setup, got {error:?}");
    };
    let display = error.to_string();
    assert!(status > 0 && !message.is_empty());
    assert!(display.contains("wcsset"));
    assert!(display.contains(&status.to_string()));
    assert!(display.contains(message.as_str()));
}

#[test]
fn row_errors_distinguish_bad_inputs_from_projection_domain_failures() {
    let wcs = CelestialWcs::from_header_cards(&cards(&TAN.replace("TAN", "SIN"))).unwrap();
    let rows = wcs
        .world_to_pixel(&[[f64::NAN, 22.0], [83.0, 91.0], [263.0, -22.0]], ZERO)
        .unwrap()
        .rows()
        .collect::<Vec<_>>();
    for (row, error, context) in [
        (rows[0], CoordinateError::NonFiniteInput, "non-finite"),
        (rows[1], CoordinateError::LatitudeOutOfRange, "90"),
    ] {
        assert_eq!(row, Err(error));
        assert!(row.unwrap_err().to_string().contains(context));
    }
    assert_eq!(wcs_checks::rejected(rows[2]), 0b11);
    assert!(
        rows[2]
            .unwrap_err()
            .to_string()
            .contains("elements 0, 1, counted from 0")
    );
}

#[test]
fn selects_primary_wcs_even_when_an_alternate_is_present() {
    let header = cards(ALTERNATE);
    for primary in [
        CelestialWcs::from_header_cards(&header).unwrap(),
        alternate(&header, ' ').unwrap(),
    ] {
        assert_eq!(primary.radesys(), Some("ICRS"));
        assert_eq!(primary.celestial_axis_indices(), [0, 1]);
        near(
            primary
                .pixel_to_world(&[[128.5, 128.5]], FITS)
                .unwrap()
                .rows()
                .collect::<Vec<_>>()[0]
                .unwrap(),
            [83.0, 22.0],
        );
    }
}

#[test]
fn selects_swapped_alternate_wcs() {
    wcs_checks::check_alternate();
}

#[test]
fn requires_an_exact_fits_wcs_key() {
    let header = cards(ALTERNATE);
    for key in ['a', '0', 'Ω', '\0'] {
        let error = alternate(&header, key).err().unwrap();
        assert_eq!(error, Error::InvalidAlternate(key));
        assert!(error.to_string().contains(&format!("{key:?}")));
    }
    let error = alternate(&header, 'Z').err().unwrap();
    assert_eq!(error, Error::NoAlternateWcs('Z'.try_into().unwrap()));
    assert!(error.to_string().contains("'Z'"));
}

#[test]
fn accepts_alternate_only_logical_cards_without_naxis() {
    let header = concat!(
        "WCSAXESZ= 2\n",
        "CTYPE1Z = 'GLON-CAR'\nCTYPE2Z = 'GLAT-CAR'\n",
        "CRPIX1Z = 1.0\nCRPIX2Z = 1.0\nCRVAL1Z = 130.0\nCRVAL2Z = 28.0\n",
        "END",
    );
    assert_eq!(header_error(header), Error::NoPrimaryWcs);
    let wcs = alternate(&cards(header), 'Z').unwrap();
    assert_eq!(
        [wcs.longitude_ctype(), wcs.latitude_ctype()],
        ["GLON-CAR", "GLAT-CAR"]
    );
    assert_eq!(wcs.radesys(), None);
    near(
        wcs.pixel_to_world(&[[1.0, 1.0]], FITS)
            .unwrap()
            .rows()
            .collect::<Vec<_>>()[0]
            .unwrap(),
        [130.0, 28.0],
    );
}

#[test]
fn sets_up_only_the_selected_wcs_and_still_parses_the_whole_header() {
    let bad_alternate = ALTERNATE.replace("CTYPE2A = 'RA---TAN'", "CTYPE2A = 'RA---XYZ'");
    let bad_primary = ALTERNATE.replacen("CTYPE1  = 'RA---TAN'", "CTYPE1  = 'RA---XYZ'", 1);
    for (header, invalid, valid) in [(bad_alternate, 'A', ' '), (bad_primary, ' ', 'A')] {
        let header = cards(&header);
        assert!(matches!(
            alternate(&header, invalid),
            Err(Error::Library(LibraryError {
                function: "wcsset",
                ..
            })),
        ));
        assert!(alternate(&header, valid).is_ok());
    }

    let bad_card = ALTERNATE.replace("CRPIX1A =                64.25", "CRPIX1A = 'bad'");
    assert!(matches!(
        header_error(&bad_card),
        Error::RejectedWcsCards { count: 1, .. }
    ));
}

#[test]
fn checks_axis_counts_for_each_wcs_and_the_image() {
    for (keyword, rejected, selected, pixel, sky) in [
        ("WCSAXES ", ' ', 'A', [64.25, 96.5], [210.0, -15.0]),
        ("WCSAXESA", 'A', ' ', [128.5, 128.5], [83.0, 22.0]),
    ] {
        let original = format!("{keyword}=                    2");
        let extra_axis = cards(&ALTERNATE.replace(&original, &format!("{keyword}= 3")));
        assert_eq!(
            alternate(&extra_axis, rejected).err(),
            Some(Error::Unsupported(Unsupported::NotTwoAxes)),
        );
        let wcs = alternate(&extra_axis, selected).unwrap();
        near(
            wcs.pixel_to_world(&[pixel], FITS)
                .unwrap()
                .rows()
                .collect::<Vec<_>>()[0]
                .unwrap(),
            sky,
        );
    }

    let cube = cards(&ALTERNATE.replace("WCSAXES =                    2", "WCSAXES = 3"));
    assert_eq!(
        CelestialWcs::from_header_cards(&cube).err(),
        Some(Error::Unsupported(Unsupported::NotTwoAxes)),
    );
}

#[test]
fn separate_handles_can_be_constructed_and_used_on_separate_threads() {
    let header = cards(TAN);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    let wcs = CelestialWcs::from_header_cards(&header).unwrap();
                    let world = wcs
                        .pixel_to_world(&[[128.5, 128.5]], FITS)
                        .unwrap()
                        .rows()
                        .collect::<Vec<_>>();
                    near(world[0].unwrap(), [83.0, 22.0]);
                })
            })
            .collect();
        for worker in workers {
            worker.join().unwrap();
        }
    });
}
