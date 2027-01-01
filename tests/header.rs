//! Header parsing and writing against the test programs of WCSLIB.

mod common;

use common::{cards, keyrec_cards, wcslib_test_text};
use wcslib::error::{ErrorKind, Unsupported};
use wcslib::header::{
    Columns, FitsValue, KeywordTypes, Location, ParseFlags, ParseOptions, RecordDefect, WcsHeader,
    WriteFlags, WriteOptions, fits_records,
};
use wcslib::keywords::PsCard;
use wcslib::{Alternate, CelestialWcs, Error, PixelOrigin, Wcs, WcsParams};

const IMAGE: &str = "NAXIS   = 2\n\
    CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\n\
    CRPIX1  = 10.0\nCRPIX2  = 20.0\n\
    CDELT1  = -0.1\nCDELT2  = 0.1\n\
    CRVAL1  = 83.0\nCRVAL2  = 22.0\n";

fn parse(text: &str, options: &ParseOptions) -> WcsHeader {
    WcsHeader::parse_cards(&cards(text), options).unwrap()
}

/// The cards of a test header that WCSLIB's programs use.
fn without_comments(name: &str) -> Vec<[u8; 80]> {
    let mut cards = keyrec_cards(name);
    cards.retain(|card| !["        ", "COMMENT ", "HISTORY "].contains(&text(&card[..8])));
    cards
}

fn text(bytes: &[u8]) -> &str {
    str::from_utf8(bytes).unwrap()
}

/// Rejected cards and reasons in the output of a WCSLIB program.
fn rejected_in(output: &str) -> Vec<(String, String)> {
    let lines: Vec<&str> = output.lines().collect();
    lines
        .windows(2)
        .filter_map(|pair| {
            let (_, reason) = pair[1].strip_prefix("  Rejected (")?.split_once("), ")?;
            Some((
                pair[0].trim_end().into(),
                reason.trim_end_matches('.').into(),
            ))
        })
        .collect()
}

fn check_rejected(header: &WcsHeader, output: &str) {
    let expected = rejected_in(output);
    assert!(!expected.is_empty());
    let actual: Vec<_> = header
        .rejected()
        .iter()
        .map(|rejected| (rejected.card.clone(), rejected.reason.clone()))
        .collect();
    assert_eq!(actual, expected);
}

fn check_other_cards(header: &WcsHeader, output: &str) {
    let (_, rest) = output
        .split_once("Non-WCS header keyrecords ignored")
        .unwrap();
    let expected: Vec<&str> = rest
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .collect();
    let actual: Vec<&str> = header.other_cards().iter().map(|card| text(card)).collect();
    assert_eq!(actual, expected);
}

/// Compare keyword values with the sections of `wcsprt` in the output. They
/// have five significant digits.
fn check_values(header: &WcsHeader, output: &str) {
    let sections: Vec<&str> = output.split(&"-".repeat(72)).skip(1).collect();
    assert_eq!(sections.len(), header.representations().len());
    for ((representation, params), section) in header.iter().zip(sections) {
        let wcs = params.unwrap().into_wcs().unwrap();
        let (_, naxis) = section.split_once("naxis: ").unwrap();
        assert_eq!(wcs.naxis().to_string(), naxis.lines().next().unwrap());
        for (name, actual) in [
            ("crpix", wcs.crpix()),
            ("cdelt", wcs.cdelt()),
            ("crval", wcs.crval()),
        ] {
            let (_, values) = section
                .split_once(&format!("      {name}: 0x<address>\n"))
                .unwrap();
            let expected: Vec<f64> = values
                .split_whitespace()
                .take(wcs.naxis())
                .map(|value| value.parse().unwrap())
                .collect();
            for (actual, expected) in actual.iter().zip(expected) {
                assert!(
                    (actual - expected).abs() <= 1e-4 * expected.abs(),
                    "{representation:?} {name}: {actual} vs {expected}"
                );
            }
        }
        let (_, values) = section.split_once("      ctype: 0x<address>\n").unwrap();
        let expected: Vec<&str> = values
            .lines()
            .take(wcs.naxis())
            .map(|line| line.trim().trim_matches('"'))
            .collect();
        assert_eq!(wcs.ctype(), expected, "{representation:?}");
    }
}

/// Write each representation, parse it and compare locations and transforms.
fn check_round_trip(header: &WcsHeader, parse: impl Fn(&[[u8; 80]]) -> WcsHeader) {
    assert_eq!(header.into_iter().len(), header.representations().len());
    for (representation, params) in header {
        let wcs = params.unwrap().into_wcs().unwrap();
        let written = wcs.to_header().unwrap();
        let copy = parse(&written);
        assert_eq!(copy.rejected(), []);
        assert_eq!(copy.representations(), std::slice::from_ref(representation));
        let copy = copy.iter().next().unwrap().1.unwrap().into_wcs().unwrap();
        assert_same_transform(&wcs, &copy);
    }
}

fn assert_same_transform(wcs: &Wcs, copy: &Wcs) {
    let pixels: Vec<f64> = (0..3)
        .flat_map(|row| {
            wcs.crpix()
                .iter()
                .enumerate()
                .map(move |(axis, pixel)| pixel + f64::from(row) * (1.0 + axis as f64))
        })
        .collect();
    let world = wcs.pixel_to_world(&pixels, PixelOrigin::OneBased).unwrap();
    assert_eq!(common::bits(world.status()), [0; 3]);
    assert_eq!(
        copy.pixel_to_world(&pixels, PixelOrigin::OneBased).unwrap(),
        world
    );
    assert_eq!(copy.ctype(), wcs.ctype());
    assert_eq!(copy.cunit(), wcs.cunit());
    assert_eq!(copy.wcsname(), wcs.wcsname());
}

/// `tpih1.c`: an image header with three representations.
#[test]
fn image_header_of_wcslib() {
    // The program accepts all extensions.
    let cards = without_comments("pih.keyrec");
    let header = WcsHeader::parse_cards(&cards, &ParseOptions::relaxed()).unwrap();
    let expected = wcslib_test_text("tpih1.out");

    let keys: String = header.alternates().map(char::from).collect();
    assert_eq!(keys, " AI");
    check_rejected(&header, &expected);
    check_other_cards(&header, &expected);
    check_values(&header, &expected);
    check_round_trip(&header, |cards| {
        WcsHeader::parse_cards(cards, &ParseOptions::strict()).unwrap()
    });
}

/// The test headers with distortions: SIP, the sequent polynomials, and those
/// that are written as TPD.
#[test]
fn distorted_headers_keep_their_transform() {
    for name in ["SIP", "SIPTPV", "TPV7", "DSS", "TNX", "ZPX"] {
        let cards = keyrec_cards(&format!("{name}.keyrec"));
        let header = WcsHeader::parse_cards(&cards, &ParseOptions::relaxed()).unwrap();
        assert!(!header.representations().is_empty());
        check_round_trip(&header, |cards| {
            WcsHeader::parse_cards(cards, &ParseOptions::relaxed()).unwrap()
        });
    }
}

/// Combinations of distortions and projections, of which WCSLIB can write only
/// some in the form they were given.
#[test]
fn combined_distortions_keep_their_transform() {
    const SIP: &str = "A_ORDER = 2\nB_ORDER = 2\nA_2_0   = 1E-3\nB_0_2   = 1E-3\n";
    const TPV: &str = "PV1_1   = 1.0\nPV2_1   = 1.0\nPV1_4   = 1.0E-2\n";
    let image = |ctype: [&str; 2], more: &str| {
        format!(
            "NAXIS   = 2\nCTYPE1  = '{}'\nCTYPE2  = '{}'\nCRPIX1  = 50.0\nCRPIX2  = 50.0\n\
             CD1_1   = -0.01\nCD2_2   = 0.01\nCRVAL1  = 30.0\nCRVAL2  = -30.0\n{more}",
            ctype[0], ctype[1]
        )
    };
    // TPV as a distortion record, which any projection can have.
    let records = |first: &str| {
        let mut text = String::new();
        for (axis, other) in [(1, 2), (2, 1)] {
            text += &format!(
                "CQDIS{axis}  = 'TPV'\nDQ{axis}     = 'NAXES: 2'\nDQ{axis}     = 'AXIS.1: {axis}'\n\
                 DQ{axis}     = 'AXIS.2: {other}'\nDQ{axis}     = 'TPV.4: 0.01'\n"
            );
        }
        text + first
    };
    let linear = "DQ1     = 'TPV.1: 1.0'\nDQ2     = 'TPV.1: 1.0'\n";
    let tan = ["RA---TAN", "DEC--TAN"];
    let tpv = ["RA---TPV", "DEC--TPV"];
    for header in [
        image(["RA---TAN-SIP", "DEC--TAN-SIP"], SIP),
        image(["DEC--TAN-SIP", "RA---TAN-SIP"], SIP),
        image(["RA---SIN-SIP", "DEC--SIN-SIP"], SIP),
        image(tpv, TPV),
        image(tpv, "PV2_1   = 0.0\nPV2_2   = 1.0\n"),
        image(tpv, &format!("{TPV}PROJP2  = 0.1\n")),
        image(["DEC--TPV", "RA---TPV"], TPV),
        image(["RA---TPU", "DEC--TPU"], TPV),
        image(tpv, &format!("{SIP}{TPV}")),
        image(["DEC--TPV", "RA---TPV"], &format!("{SIP}{TPV}")),
        image(tan, &records(linear)),
        image(tan, &records("DQ1     = 'TPV.3: 1.0'\n")),
        image(tan, &records(&format!("{linear}PV1_3   = 170.0\n"))),
        image(["RA---SIN", "DEC--SIN"], &records(linear)),
        "NAXIS   = 3\nCTYPE1  = 'FREQ'\nCTYPE2  = 'RA---TPV'\nCTYPE3  = 'DEC--TPV'\n\
         CRPIX2  = 50.0\nCRPIX3  = 50.0\nCDELT1  = 1E6\nCDELT2  = -0.01\nCDELT3  = 0.01\n\
         CRVAL1  = 1E9\nCRVAL2  = 150.0\nCRVAL3  = -30.0\nPV2_4   = 1E-2\n"
            .into(),
    ] {
        let parsed = parse(&header, &ParseOptions::relaxed());
        assert_eq!(parsed.rejected(), [], "{header}");
        assert!(parsed.params(' ').unwrap().into_wcs().is_ok(), "{header}");
        check_round_trip(&parsed, |cards| {
            WcsHeader::parse_cards(cards, &ParseOptions::default()).unwrap()
        });
    }
}

/// A distortion on one axis must not determine how the other axis is written.
#[test]
fn mixed_distortions_keep_each_axis() -> Result<(), Error> {
    let sip = "CPDIS1  = 'SIP'\nDP1     = 'NAXES: 2'\nDP1     = 'SIP.FWD.2_0: 1E-4'\n\
               CPDIS2  = 'TPD'\nDP2     = 'NAXES: 2'\nDP2     = 'TPD.FWD.6: 1E-4'";
    let tpv = "CQDIS1  = 'TPV'\nDQ1     = 'NAXES: 2'\nDQ1     = 'TPV.1: 1'\nDQ1     = 'TPV.4: 0.02'\n\
               CQDIS2  = 'TPD'\nDQ2     = 'NAXES: 2'\nDQ2     = 'AXIS.1: 2'\nDQ2     = 'AXIS.2: 1'\n\
               DQ2     = 'TPD.FWD.4: 0.02'";
    // Add 1e-4 p² to each pixel before CD, or 0.02 x² to each coordinate after CD.
    for (records, expected) in [(sip, [0.4016, 0.6036]), (tpv, [0.4032, 0.6072])] {
        let header = format!(
            "NAXIS   = 2\nCTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\n\
             CD1_1   = 0.01\nCD2_2   = 0.01\n{records}"
        );
        let mut image = Wcs::from_header_cards(&cards(&header))?;
        let check = |written: &[[u8; 80]]| -> Result<(), Error> {
            let copy = Wcs::from_header_cards(written)?;
            let result = copy.pixel_to_world_steps(&[40.0, 60.0], PixelOrigin::OneBased)?;
            assert!(result.all_valid());
            assert_eq!(result.intermediate().len(), expected.len());
            for (value, wanted) in result.intermediate().iter().zip(expected) {
                assert!((value - wanted).abs() < 1e-12, "{value} vs {wanted}");
            }
            Ok(())
        };
        check(&image.to_header()?)?;
        let mut array = image.to_params()?;
        array.set_image_array_column(Some(5))?;
        let mut list = image.to_params()?;
        list.set_pixel_list_columns(&[Some(3), Some(4)])?;
        for params in [array, list] {
            assert!(params.into_wcs()?.to_header().is_err());
        }
        image.write_distortion_as_tpd()?;
        check(&image.to_header()?)?;
    }
    Ok(())
}

/// `twcslint`: every way to get a card of an image header rejected.
#[test]
fn rejected_cards_of_wcslib() {
    let header =
        WcsHeader::parse_cards(&keyrec_cards("wcslint.keyrec"), &ParseOptions::strict()).unwrap();
    check_rejected(&header, &wcslib_test_text("twcslint.out"));
}

/// `tbth1.c`: image arrays and a pixel list in one table.
#[test]
fn table_header_of_wcslib() {
    let cards = without_comments("bth.keyrec");
    let header = WcsHeader::parse_table_cards(&cards, &ParseOptions::relaxed()).unwrap();
    let expected = wcslib_test_text("tbth1.out");

    let found: Vec<_> = header
        .representations()
        .iter()
        .map(|found| (char::from(found.alternate), found.location.clone()))
        .collect();
    let array = |column| Location::ImageArray { column };
    let list = Location::PixelList {
        columns: vec![8, 9, 10],
    };
    assert_eq!(
        found,
        [
            (' ', Location::Image),
            ('I', array(33)),
            ('I', array(44)),
            ('B', array(77)),
            ('P', list)
        ]
    );
    check_rejected(&header, &expected);
    check_other_cards(&header, &expected);
    check_values(&header, &expected);

    // The image has only the primary one.
    assert!(header.alternates().eq([Alternate::PRIMARY]));
    // The lookups find the same structs.
    assert_eq!(header.params(' ').unwrap().naxis(), 4);
    assert_eq!(
        header.image_array_params(77, 'B').unwrap().alternate(),
        'B'.try_into().unwrap()
    );
    assert_eq!(header.pixel_list_params('P').unwrap().naxis(), 3);
    assert_eq!(
        header.image_array_params(77, 'I').err(),
        Some(Error::NoAlternateWcs('I'.try_into().unwrap()))
    );
    assert_eq!(
        header.pixel_list_params(' ').err(),
        Some(Error::NoPrimaryWcs)
    );

    // Keywords of image headers are not standard in a table.
    check_round_trip(&header, |cards| {
        WcsHeader::parse_table_cards(
            cards,
            &ParseOptions::standard().flags(ParseFlags::INHERIT_ALL),
        )
        .unwrap()
    });
}

#[test]
fn selects_columns_and_keyword_types_of_a_table() {
    let cards = without_comments("bth.keyrec");
    let count = |types, columns| {
        let options = ParseOptions::relaxed()
            .keyword_types(types)
            .columns(columns);
        let header = WcsHeader::parse_table_cards(&cards, &options)?;
        Ok::<_, Error>(header.representations().len())
    };
    // The image header also has keywords for I, which the image arrays inherit
    // if they are read.
    assert_eq!(count(KeywordTypes::IMAGE_HEADER, Columns::All), Ok(2));
    // Column 33 has axis keywords only by inheritance.
    assert_eq!(count(KeywordTypes::IMAGE_ARRAY, Columns::All), Ok(2));
    assert_eq!(
        count(KeywordTypes::IMAGE_ARRAY, Columns::Only(vec![44])),
        Ok(1)
    );
    assert_eq!(
        count(KeywordTypes::IMAGE_ARRAY, Columns::Except(vec![44])),
        Ok(1)
    );
    let only = ParseOptions::relaxed().keyword_types(KeywordTypes::IMAGE_ARRAY);
    for (columns, column) in [
        (Columns::Only(vec![44]), 44),
        (Columns::Except(vec![44]), 77),
    ] {
        let header = WcsHeader::parse_table_cards(&cards, &only.clone().columns(columns)).unwrap();
        let found = &header.representations()[0].location;
        assert_eq!(*found, Location::ImageArray { column });
    }
    assert_eq!(
        count(KeywordTypes::PIXEL_LIST, Columns::Only(vec![8, 9, 10])),
        Ok(1)
    );
    // A matrix element connects column 8 with a column that is not selected.
    assert!(matches!(
        count(KeywordTypes::PIXEL_LIST, Columns::Only(vec![8])),
        Err(Error::Library(error)) if error.function == "wcsbth" && error.status == 3
    ));
    for columns in [
        Columns::Only(vec![]),
        Columns::Only(vec![0]),
        Columns::Except(vec![1000]),
    ] {
        assert!(matches!(
            count(KeywordTypes::ALL, columns),
            Err(Error::InvalidArgument { .. })
        ));
    }
}

/// The primary pixel list is not the first representation of this header, and
/// the image arrays inherit parameters.
#[test]
fn table_with_primary_pixel_list_and_inherited_parameters() {
    let header = WcsHeader::parse_table_cards(
        &cards(
            "TFIELDS = 4\nCTYPE1  = 'RA---ZPN'\nCTYPE2  = 'DEC--ZPN'\nPV2_1   = 1.0\nPV2_3   = 0.1\n\
             1CRVL1  = 7.0\nTCTYP3  = 'RA---TAN'\nTCTYP4  = 'DEC--TAN'\nTCRPX3  = 10.0\nTCRPX4  = 20.0",
        ),
        &ParseOptions::relaxed(),
    )
    .unwrap();
    let array = header.image_array_params(1, Alternate::PRIMARY).unwrap();
    assert_eq!(array.crval(), [7.0, 0.0]);
    assert_eq!(array.pv().len(), 2);
    let list = header.pixel_list_params(Alternate::PRIMARY).unwrap();
    assert_eq!(list.ctype(), ["RA---TAN", "DEC--TAN"]);
    assert_eq!(list.crpix(), [10.0, 20.0]);
}

/// Keywords of the image header are defaults for every image array, note 5 of
/// `wcshdr.h`.
#[test]
fn every_image_array_inherits_the_matrix() {
    let parse = |matrix: &str| {
        let text = format!("TFIELDS = 2\n{matrix}\n1CRVL1  = 10.0\n1CRVL2  = 20.0");
        WcsHeader::parse_table_cards(&cards(&text), &ParseOptions::relaxed()).unwrap()
    };
    let header = parse("CD1_1   = 2.0\nCD1_2   = 1.0\nCD2_1   = -1.0\nCD2_2   = 3.0");
    for (column, crval) in [(1, 10.0), (2, 20.0)] {
        let array = header.image_array_params(column, ' ').unwrap();
        assert_eq!(array.cd(), Some([2.0, 1.0, -1.0, 3.0].as_slice()));
        // CRVAL plus the matrix times the pixel
        let wcs = array.into_wcs().unwrap();
        let world = wcs.pixel_to_world_one([1.0, 1.0], PixelOrigin::OneBased);
        assert_eq!(world.unwrap(), [crval + 3.0, 2.0]);
    }

    let header = parse("CROTA2  = 30.0");
    for column in [1, 2] {
        let array = header.image_array_params(column, ' ').unwrap();
        assert_eq!(array.crota(), Some([0.0, 30.0].as_slice()));
    }
}

/// The keyword of a column overrides that of the image header, whatever their
/// order, note 5 of `wcshdr.h`.
#[test]
fn keywords_of_a_column_override_their_defaults() {
    let defaults = "RESTFRQ = 1.0E9\nEQUINOX = 1950.0";
    let list = "TCTYP1  = 'FREQ'\nRFRQ1   = 1.4E9\nEQUI1   = 2000.0";
    let array = "1CTYP1  = 'FREQ'\nRFRQ1   = 1.4E9\nEQUI1   = 2000.0";
    for column in [list, array] {
        for text in [
            format!("TFIELDS = 1\n{defaults}\n{column}"),
            format!("TFIELDS = 1\n{column}\n{defaults}"),
        ] {
            let options = ParseOptions::relaxed();
            let header = WcsHeader::parse_table_cards(&cards(&text), &options).unwrap();
            assert_eq!(header.representations().len(), 1);
            let params = header.iter().next().unwrap().1.unwrap();
            assert_eq!(params.restfrq(), Some(1.4e9), "{text}");
            assert_eq!(params.equinox(), Some(2000.0), "{text}");
        }
    }
}

/// Note 5 of `wcshdr.h` lists keywords that are always inherited, without a
/// flag. `DATE-OBS` needs one.
#[test]
fn some_keywords_are_always_inherited() {
    let text = "TFIELDS = 1\nTCTYP1  = 'FREQ'\nDATE-OBS= '2027-01-01'\n\
                TIMESYS = 'TT'\nMJDREF  = 51544.5\nRESTFRQ = 1.4E9\nSPECSYS = 'BARYCENT'";
    let header = WcsHeader::parse_table_cards(&cards(text), &ParseOptions::standard()).unwrap();
    let list = header.pixel_list_params(' ').unwrap();
    let time = list.time_keywords();
    assert_eq!((time.dateobs.as_str(), time.timesys.as_str()), ("", "TT"));
    assert_eq!((time.mjdrefi, time.mjdreff), (Some(51544.0), Some(0.5)));
    assert_eq!(list.restfrq(), Some(1.4e9));
    assert_eq!(list.specsys(), "BARYCENT");
}

/// The table in the module documentation.
#[test]
fn levels_treat_nonstandard_cards_as_documented() {
    #[derive(Debug, PartialEq)]
    enum Effect {
        Accepted,
        Ignored,
        Rejected,
    }
    use Effect::{Accepted, Ignored, Rejected};

    let rows = [
        ("CROTA2  = 30.0", [Rejected, Accepted, Accepted, Accepted]),
        ("EPOCH   = 1950.0", [Rejected, Accepted, Accepted, Accepted]),
        ("VELREF  = 257", [Rejected, Accepted, Accepted, Accepted]),
        ("RESTFREQ= 1.4E9", [Rejected, Accepted, Accepted, Accepted]),
        ("EPOCHA  = 1950.0", [Rejected, Ignored, Accepted, Rejected]),
        ("RADECSYS= 'FK5'", [Rejected, Ignored, Accepted, Rejected]),
        ("PC001002= 0.5", [Rejected, Ignored, Accepted, Rejected]),
        ("MJD-REF = 5.0", [Rejected, Ignored, Accepted, Rejected]),
        ("CRPIX01 = 3.0", [Rejected, Ignored, Ignored, Rejected]),
        ("LONPOLE2= 5.0", [Rejected, Ignored, Ignored, Rejected]),
        ("CRPIX1  = 'x'", [Rejected, Rejected, Rejected, Rejected]),
        (
            "CD1_2   = 0.5\nPC1_2   = 0.5",
            [Accepted, Accepted, Accepted, Accepted],
        ),
        ("PROJP1  = 1.0", [Rejected, Ignored, Accepted, Rejected]),
    ];
    for (card, expected) in rows {
        let header = format!("{IMAGE}CTYPE1A = 'X'\n{card}");
        let options = [
            ParseOptions::strict(),
            ParseOptions::standard(),
            ParseOptions::relaxed(),
            ParseOptions::default(),
        ];
        let actual = options.map(|options| {
            let parsed = parse(&header, &options);
            if !parsed.rejected().is_empty() {
                Rejected
            } else if parsed.other_cards().len() > 1 {
                Ignored
            } else {
                Accepted
            }
        });
        assert_eq!(actual, expected, "{card}");
        // The short form treats it like the default options.
        match Wcs::from_header_cards(&cards(&header)) {
            Ok(_) => assert_eq!(expected[3], Accepted, "{card}"),
            Err(Error::RejectedWcsCards { count: 1, first }) => {
                assert_eq!(expected[3], Rejected, "{card}");
                assert_eq!(first.card, card);
                assert!(!first.reason.is_empty());
            }
            Err(error) => panic!("{card}: {error}"),
        }
    }
}

/// Each flag accepts its extension and no other one does.
#[test]
fn parse_flags_accept_one_extension_each() {
    let image = format!("{IMAGE}CTYPE1A = 'X'\n");
    let table = "TFIELDS = 3\n1CTYP1  = 'FREQ'\n1CTY1A  = 'X'\n";
    let parse = |text: &str, flags| {
        let options = ParseOptions::standard().flags(flags | ParseFlags::REJECT);
        if text.starts_with("TFIELDS") {
            WcsHeader::parse_table_cards(&cards(text), &options).unwrap()
        } else {
            WcsHeader::parse_cards(&cards(text), &options).unwrap()
        }
    };
    for (flag, base, card) in [
        (ParseFlags::ALTERNATE_CROTA, &*image, "CROTA2A = 30.0"),
        (ParseFlags::ALTERNATE_VELREF, &image, "VELREFA = 257"),
        (ParseFlags::PADDED_CD, &image, "CD001002= 0.5"),
        (ParseFlags::PADDED_PC, &image, "PC001002= 0.5"),
        (ParseFlags::PROJP, &image, "PROJP1  = 1.0"),
        (ParseFlags::LEADING_ZERO_CD, &image, "CD01_02 = 0.5"),
        (ParseFlags::LEADING_ZERO_PC, &image, "PC01_02 = 0.5"),
        (ParseFlags::LEADING_ZERO_PV, &image, "PV02_01 = 0.5"),
        (ParseFlags::LEADING_ZERO_PS, &image, "PS02_01 = 'x'"),
        (ParseFlags::COLUMN_DATE_OBS, table, "DOBS1   = '2000-01-01'"),
        (ParseFlags::COLUMN_OBSGEO, table, "OBSGL1  = 1.0"),
        (ParseFlags::RADECSYS, &image, "RADECSYS= 'FK5'"),
        (ParseFlags::ALTERNATE_EPOCH, &image, "EPOCHA  = 1950.0"),
        (ParseFlags::VSOURCE, &image, "VSOURCE = 3.0"),
        (ParseFlags::DATE_REF, &image, "MJD-REF = 5.0"),
        (ParseFlags::LONG_KEYWORDS, table, "1CRPX1A = 3.0"),
        (ParseFlags::COLUMN_AXIS_NAMES, table, "1CNAM1  = 'x'"),
        (ParseFlags::INHERIT_AUXILIARY, table, "EQUINOX = 2000.0"),
        (ParseFlags::INHERIT_ALL, table, "CRPIX1  = 3.0"),
    ] {
        let text = format!("{base}{card}");
        assert_eq!(parse(&text, flag).rejected(), [], "{card}");
        // Inheriting all keywords includes the auxiliary ones.
        let mut others = ParseFlags::ALL.without(flag);
        if flag == ParseFlags::INHERIT_AUXILIARY {
            others = others.without(ParseFlags::INHERIT_ALL);
        }
        let header = parse(&text, others);
        assert_eq!(header.rejected().len(), 1, "{card}");
        assert_eq!(header.rejected()[0].card, card);
    }
}

/// FITS allows `D` in the exponent of a number.
#[test]
fn reads_exponents_with_the_letter_d() {
    let image = "NAXIS   = 1\nCRVAL1  = 1.5D2\nCRPIX1  = -25d-1\nCDELT1  = 3.D+00\n\
                 MJDREF  = 5.154475D4";
    let params = WcsParams::from_header_cards(&cards(image)).unwrap();
    assert_eq!(
        (params.crval(), params.crpix(), params.cdelt()),
        (&[150.0][..], &[-2.5][..], &[3.0][..])
    );
    let time = params.time_keywords();
    assert_eq!((time.mjdrefi, time.mjdreff), (Some(51544.0), Some(0.75)));

    let table = cards("TFIELDS = 1\n1CRVL1  = 1.5D-2");
    let header = WcsHeader::parse_table_cards(&table, &ParseOptions::default()).unwrap();
    assert_eq!(header.image_array_params(1, ' ').unwrap().crval(), [0.015]);

    let records = fits_records(&cards("A       = 1.5D2\nB       = (1.5d2, -2.5D-1)")).unwrap();
    assert_eq!(records[0].value, Some(FitsValue::Float(150.0)));
    assert_eq!(records[1].value, Some(FitsValue::Complex(150.0, -0.25)));
}

#[test]
fn values_out_of_range_are_rejected() {
    let header = IMAGE.replace("CRPIX1  = 10.0", "CRPIX1  = 1E400");
    assert!(matches!(
        Wcs::from_header_cards(&cards(&header)),
        Err(Error::RejectedWcsCards { count: 1, first }) if first.card == "CRPIX1  = 1E400"
    ));
    let record = &fits_records(&cards("A       = 1E400")).unwrap()[0];
    assert_eq!(
        (&record.value, &record.defects[..]),
        (&None, &[RecordDefect::Value][..])
    );
}

/// Some keywords of a digitized sky survey plate do not replace the WCS.
#[test]
fn ignores_an_incomplete_plate_solution() {
    let stray = "PLTRAH  = 5\nCNPIX1  = 1\nAMDX1   = 67.0\nPLATEID = 'A2OP'";
    let header = parse(&format!("{IMAGE}{stray}"), &ParseOptions::default());
    let wcs = header.wcs(' ').unwrap();
    assert_eq!(wcs.crval(), [83.0, 22.0]);
    assert_eq!(header.other_cards().len(), 5);
    let alone = parse(&format!("NAXIS   = 2\n{stray}"), &ParseOptions::default());
    assert_eq!(alone.wcs(' ').err(), Some(Error::NoPrimaryWcs));
}

#[test]
fn too_many_axes_are_an_error() {
    let refused = Some(Error::Unsupported(Unsupported::TooManyAxes));
    for card in [
        "PC1_099 = 1.0",
        "PC001099= 1.0",
        "CRPIX40 = 1.0",
        "WCSAXES = 40",
    ] {
        let header = WcsHeader::parse_cards(&cards(card), &ParseOptions::relaxed());
        assert_eq!(header.err(), refused, "{card}");
    }
    let header = WcsHeader::parse_table_cards(&cards("WCAX1   = 99"), &ParseOptions::default());
    assert_eq!(header.err(), refused);
    // One axis per column, which only WCSLIB counts.
    let list: String = (1..=40).map(|n| format!("TCTYP{n:<3}= 'X'\n")).collect();
    let header = WcsHeader::parse_table_cards(&cards(&list), &ParseOptions::default());
    assert!(matches!(header, Err(Error::Library(error)) if error.message.contains("axes")));
}

#[test]
fn header_without_wcs_has_no_representation() {
    let plain = "SIMPLE  = T\nBITPIX  = 8\nNAXIS   = 2\nNAXIS1  = 5\nNAXIS2  = 5\nCD1     = 3\nEND";
    let header = parse(plain, &ParseOptions::default());
    assert_eq!(header.representations(), []);
    assert_eq!(header.other_cards(), cards(plain));
    assert_eq!(header.wcs(' ').err(), Some(Error::NoPrimaryWcs));
    assert_eq!(
        header.wcs('B').err(),
        Some(Error::NoAlternateWcs('B'.try_into().unwrap()))
    );
    assert_eq!(header.wcs('b').err(), Some(Error::InvalidAlternate('b')));
    assert_eq!(
        WcsParams::from_header_cards(&cards(plain)).err(),
        Some(Error::NoPrimaryWcs)
    );

    // A name alone makes a linear WCS, even the one that WCSLIB uses as mark.
    let named = plain.replace("END", "WCSNAME = 'DEFAULTS'");
    assert_eq!(
        parse(&named, &ParseOptions::default())
            .wcs(' ')
            .unwrap()
            .naxis(),
        2
    );
}

#[test]
fn string_without_closing_quote_does_not_hide_the_next_card() {
    let header = IMAGE
        .replace("'DEC--TAN'", "'DEC--TAN")
        .replace("CRPIX1  = 10.0", "CRPIX1  = 10.0 / it's");
    let header = parse(&header, &ParseOptions::default());
    assert_eq!(header.rejected().len(), 1);
    assert_eq!(header.rejected()[0].card, "CTYPE2  = 'DEC--TAN");
    assert_eq!(header.params(' ').unwrap().crpix(), [10.0, 20.0]);
}

#[test]
fn replaces_the_wcs_of_a_header() {
    let image = format!("SIMPLE  = T\n{IMAGE}OBJECT  = 'Crab'\nEND");
    let header = parse(&image, &ParseOptions::default());
    let mut params = header.params(' ').unwrap();
    params.set_crval(&[10.0, -5.0]).unwrap();
    let wcs = params.into_wcs().unwrap();

    let (end, other) = header.other_cards().split_last().unwrap();
    let mut cards = other.to_vec();
    cards.extend(wcs.to_header().unwrap());
    cards.push(*end);
    let copy = Wcs::from_header_cards(&cards).unwrap();
    assert_eq!(copy.crval(), [10.0, -5.0]);
    assert_same_transform(&wcs, &copy);
}

#[test]
fn written_numbers_have_the_precision_asked_for() {
    let mut params = WcsParams::new(2).unwrap();
    params.set_ctype(&["GLON-CAR", "GLAT-CAR"]).unwrap();
    params.set_crval(&[100.0 / 3.0, 0.0]).unwrap();
    // A rotation with small elements that the readable form rounds.
    params.set_cd(&[1.0, 1e-9 / 3.0, -1e-9 / 3.0, 1.0]).unwrap();
    let wcs = params.into_wcs().unwrap();

    let value = |options: WriteOptions, keyword: &str| {
        let header = wcs.to_header_string_with(&options).unwrap();
        assert_eq!(header.len() % 80, 0);
        let start = header.find(keyword).unwrap() + 10;
        header[start..start + 25]
            .split('/')
            .next()
            .unwrap()
            .trim()
            .to_owned()
    };
    let text = wcs.to_header_string().unwrap();
    assert_eq!(text.as_bytes(), wcs.to_header().unwrap().as_flattened());
    let digits = |digits| WriteOptions::new().significant_digits(digits);
    assert_eq!(
        value(WriteOptions::new(), "CRVAL1").parse(),
        Ok(100.0 / 3.0)
    );
    assert_eq!(value(WriteOptions::new(), "PC1_2").parse(), Ok(1e-9 / 3.0));
    assert_eq!(value(digits(12), "CRVAL1"), "33.3333333333");
    assert_eq!(value(digits(12).exponent(), "CRVAL1"), "3.333333333333E+01");
    let readable: f64 = value(WriteOptions::new().readable(), "PC1_2")
        .parse()
        .unwrap();
    assert!((readable - 1e-9 / 3.0).abs() < 1e-14 && readable != 1e-9 / 3.0);
    for invalid in [0, 11, 18] {
        assert!(matches!(
            wcs.to_header_with(&digits(invalid)),
            Err(Error::InvalidArgument { .. })
        ));
    }
}

/// The same WCS for an image and for columns of a table.
#[test]
fn column_numbers_choose_the_form_of_the_header() {
    let mut params = WcsParams::from_header_cards(&cards(IMAGE)).unwrap();
    let keywords = |params: &WcsParams| {
        let cards = params.clone().into_wcs().unwrap().to_header()?;
        Ok::<String, Error>(cards.iter().map(|card| text(&card[..8])).collect())
    };
    assert!(keywords(&params).unwrap().contains("CTYPE1  "));
    params.set_pixel_list_columns(&[Some(3), Some(14)]).unwrap();
    assert!(keywords(&params).unwrap().contains("TCTY14  "));
    params.set_pixel_list_columns(&[None, Some(14)]).unwrap();
    assert!(matches!(
        keywords(&params),
        Err(Error::InvalidArgument { .. })
    ));
    params.set_image_array_column(Some(7)).unwrap();
    assert!(keywords(&params).unwrap().contains("1CTY7   "));
}

/// WCSLIB reads native TPV through column parameters but ignores
/// image keywords for SIP and TPD in a table.
#[test]
fn table_headers_require_column_distortion_keywords() -> Result<(), Error> {
    for (projection, records, x) in [
        (
            "TAN-SIP",
            "A_ORDER = 2\nB_ORDER = 2\nA_2_0   = 1E-4\nB_0_2   = 1E-4",
            0.8064_f64,
        ),
        (
            "TAN",
            "CPDIS1  = 'TPD'\nDP1     = 'NAXES: 2'\nDP1     = 'TPD.FWD.4: 1E-4'",
            0.8064,
        ),
        ("TPV", "PV1_1   = 1\nPV2_1   = 1\nPV1_4   = 0.1", 0.864),
    ] {
        let header = format!(
            "NAXIS   = 2\nCTYPE1  = 'RA---{projection}'\nCTYPE2  = 'DEC--{projection}'\n\
             CD1_1   = 0.01\nCD2_2   = 0.01\n{records}"
        );
        let image = Wcs::from_header_cards(&cards(&header))?;
        // At pixel (80, 0), SIP and TPD add 1e-4 * 80² pixels before CD,
        // TPV adds 0.1 * 0.8² degrees after CD. Then invert the TAN projection.
        let check = |wcs: Wcs| -> Result<(), Error> {
            let [lon, lat] = wcs.pixel_to_world_one([80.0, 0.0], PixelOrigin::OneBased)?;
            assert!((lon - x.to_radians().atan().to_degrees()).abs() < 1e-12);
            assert!(lat.abs() < 1e-12);
            Ok(())
        };
        check(Wcs::from_header_cards(&image.to_header()?)?)?;
        let mut array = image.to_params()?;
        array.set_image_array_column(Some(5))?;
        let mut list = image.to_params()?;
        list.set_pixel_list_columns(&[Some(3), Some(4)])?;
        for params in [array, list] {
            let mut table = params.into_wcs()?;
            if projection == "TPV" {
                let written = table.to_header()?;
                let parsed = WcsHeader::parse_table_cards(&written, &ParseOptions::standard())?;
                assert_eq!(parsed.representations().len(), 1);
                check(parsed.iter().next().unwrap().1?.into_wcs()?)?;
                table.write_distortion_as_tpd()?;
            }
            for error in [
                table.to_header().unwrap_err(),
                table.to_header_string().unwrap_err(),
            ] {
                assert!(
                    matches!(&error, Error::Library(e) if e.function == "wcshdo"
                        && e.kind == ErrorKind::InvalidParameter),
                    "{projection}: {error}"
                );
            }
        }
    }
    Ok(())
}

/// The long forms of keywords in a table.
#[test]
fn write_flags_choose_the_keywords_of_tables() {
    let header =
        WcsHeader::parse_table_cards(&without_comments("bth.keyrec"), &ParseOptions::relaxed())
            .unwrap();
    let wcs = header.pixel_list_params('P').unwrap().into_wcs().unwrap();
    let keywords = |flags| -> Vec<String> {
        wcs.to_header_with(&WriteOptions::new().flags(flags))
            .unwrap()
            .iter()
            .map(|card| text(&card[..8]).trim_end().to_owned())
            .collect()
    };
    for (flag, short, long, safe) in [
        (WriteFlags::COLUMN_DATE_OBS, "DATE-OBS", "DOBS8", true),
        (WriteFlags::LONG_MATRIX, "TP8_9P", "TPC8_9P", true),
        (WriteFlags::LONG_PARAMETERS, "TV9_3P", "TPV9_3P", true),
        (WriteFlags::LONG_KEYWORDS, "TCTY8P", "TCTYP8P", true),
        (WriteFlags::LONG_AXIS_NAMES, "TCNA8P", "TCNAM8P", false),
        (WriteFlags::PIXEL_LIST_NAME, "TWCS8P", "WCSN8P", false),
    ] {
        for (flags, long_form) in [
            (WriteFlags::NONE, false),
            (flag, true),
            (WriteFlags::SAFE, safe),
            (WriteFlags::ALL.without(flag), false),
            (WriteFlags::ALL, true),
        ] {
            let keywords = keywords(flags);
            let has = |name| keywords.iter().any(|keyword| keyword == name);
            assert_eq!(
                (has(short), has(long)),
                (!long_form, long_form),
                "{flags:?}: {short} or {long}"
            );
        }
    }
}

#[test]
fn quotes_in_text_survive_or_are_refused() {
    let mut params = WcsParams::new(1).unwrap();
    params.set_wcsname("Barnard's star").unwrap();
    let wcs = params.clone().into_wcs().unwrap();
    let copy = Wcs::from_header_cards(&wcs.to_header().unwrap()).unwrap();
    assert_eq!(copy.wcsname(), "Barnard's star");

    let quotes = "'".repeat(68);
    let mut name = params.clone();
    name.set_wcsname(&quotes).unwrap();
    params
        .set_ps(&[PsCard {
            fits_axis: 1,
            index: 0,
            value: quotes,
        }])
        .unwrap();
    for params in [name, params] {
        assert!(matches!(
            params.into_wcs().unwrap().to_header(),
            Err(Error::InvalidArgument { .. })
        ));
    }
}

/// `tfitshdr.c`: all types of values and syntax errors.
#[test]
fn keyword_records_of_wcslib() {
    let options = ParseOptions::standard();
    let cards = keyrec_cards("fitshdr.keyrec");
    let header = WcsHeader::parse_cards(&cards, &options);
    // The header has cards after END, which the WCS parser refuses.
    assert!(matches!(header, Err(Error::InvalidCard(_))));

    // This function reads also what the WCS parsers refuse.
    let other = fits_records(&common::cards("D2IMDIS1= 'x'\nNAXIS   = 40")).unwrap();
    assert_eq!(other[1].value, Some(FitsValue::Integer(40)));

    let records = fits_records(&cards).unwrap();
    let expected = wcslib_test_text("tfitshdr.out");
    let blocks: Vec<&str> = expected
        .lines()
        .skip_while(|line| !line.contains("rejected:"))
        .collect();
    let mut compared = 0;
    let mut records = records
        .iter()
        .skip_while(|record| record.keyword != "UNDEF");
    for pair in blocks[2..].chunks(2).take_while(|pair| !pair[0].is_empty()) {
        let (number, rest) = (&pair[0][..4], &pair[0][4..]);
        let status: u32 = rest[..5].trim().parse().unwrap();
        let keyword = rest[7..15].trim_end();
        let kind: i32 = rest[15..18].trim().parse().unwrap();
        // The program does not list valid comments, blank cards and END. A
        // continued string is one record here.
        if keyword == "CONTINUE" && kind > 8 {
            continue;
        }
        let record = records
            .by_ref()
            .find(|record| !matches!(record.keyword.as_str(), "" | "COMMENT"))
            .unwrap();
        assert_eq!(record.keyword, keyword, "{number}");
        let value = rest[18..].trim();
        match &record.value {
            None => assert!(kind <= 0, "{number}"),
            Some(FitsValue::Logical(actual)) => assert_eq!(*actual, value == "T"),
            Some(FitsValue::Integer(actual)) => assert_eq!(Ok(*actual), value.parse()),
            Some(FitsValue::LongInteger(actual)) => {
                assert_eq!(actual, value.trim_start_matches('+'));
            }
            Some(FitsValue::Float(actual)) => {
                let value: f64 = value.parse().unwrap();
                assert!((actual / value - 1.0).abs() < 1e-6, "{number}");
            }
            Some(FitsValue::Complex(re, im)) => {
                let parts: Vec<f64> = value
                    .split_whitespace()
                    .map(|x| x.parse().unwrap())
                    .collect();
                assert_eq!([*re, *im], parts[..]);
            }
            Some(FitsValue::Text(actual)) if kind > 8 => {
                assert_eq!(actual, "The quick brown fox jumps over the lazy dog");
            }
            Some(FitsValue::Text(actual)) => assert_eq!(format!("\"{actual}\""), value),
        }
        let bits = [
            RecordDefect::Keyword,
            RecordDefect::Value,
            RecordDefect::Comment,
            RecordDefect::Record,
            RecordDefect::AfterEnd,
        ];
        let status = if kind > 8 { 4 } else { status };
        for (bit, defect) in bits.into_iter().enumerate() {
            let set = status & (1 << bit) != 0;
            assert_eq!(record.defects.contains(&defect), set, "{number}");
        }
        // The line after has the comment, or the whole card if it is invalid. A
        // unit is part of the comment there.
        if kind <= 8 && record.unit.is_none() {
            assert_eq!(record.comment, pair[1].trim_end(), "{number}");
        }
        compared += 1;
    }
    assert_eq!(compared, 57);
    // The cards after END that the program does not see.
    let trailing = records.filter(|record| record.defects.contains(&RecordDefect::AfterEnd));
    assert_eq!(trailing.count(), 3);
}

/// Each card of a continued string can have a part of the comment.
#[test]
fn continued_strings_are_one_record() {
    let text = "LONG    = 'first, &' / one\nCONTINUE  'second' / two\nNEXT    = 1";
    let records = fits_records(&cards(text)).unwrap();
    assert_eq!(records.len(), 2);
    assert_eq!(
        records[0].value,
        Some(FitsValue::Text("first, second".to_owned()))
    );
    assert_eq!(records[0].comment, "one two");
    assert_eq!(records[1].keyword, "NEXT");
}

/// FITS allows only the characters 32 to 126 in a card. Every function that
/// reads one returns an error before WCSLIB sees another character.
#[test]
fn cards_with_control_characters_are_an_error() {
    let valid = cards("PV2_2   =    0.20902885741097\nPV2_2A  =    0.20902885741097");
    let options = [
        ParseOptions::strict(),
        ParseOptions::standard(),
        ParseOptions::relaxed(),
        ParseOptions::relaxed().report_ignored(),
    ];
    for byte in (0..b' ').chain(127..=255) {
        // In the keyword, in the value, and at the end of the card.
        for position in [3, 32, 79] {
            let mut cards = valid.clone();
            cards[1][position] = byte;
            let bytes = cards.as_flattened();
            let mut errors = vec![
                fits_records(&cards).err(),
                Wcs::from_header_cards(&cards).err(),
                Wcs::from_header_bytes(bytes).err(),
                Wcs::from_header_cards_lenient(&cards).err(),
                Wcs::from_header_bytes_lenient(bytes).err(),
                WcsParams::from_header_cards(&cards).err(),
                CelestialWcs::from_header_cards(&cards).err(),
            ];
            for options in &options {
                errors.extend([
                    WcsHeader::parse_cards(&cards, options).err(),
                    WcsHeader::parse_bytes(bytes, options).err(),
                    WcsHeader::parse_table_cards(&cards, options).err(),
                    WcsHeader::parse_table_bytes(bytes, options).err(),
                ]);
            }
            for error in errors {
                assert_eq!(error, Some(Error::InvalidCard(1)), "{byte} at {position}");
            }
        }
    }
}
