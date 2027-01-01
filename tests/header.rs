//! Header parsing and writing against the test programs of WCSLIB.

mod common;

use common::{cards, keyrec_cards, wcslib_test_file};
#[cfg(wcslib_fixes)]
use wcslib_rust::header_parse::{Alternate, Columns, KeywordTypes, Location};
use wcslib_rust::header_parse::{
    FitsValue, ParseFlags, ParseOptions, RecordDefect, WcsHeader, fits_records,
};
#[cfg(wcslib_fixes)]
use wcslib_rust::header_write::WriteFlags;
use wcslib_rust::header_write::WriteOptions;
use wcslib_rust::{Error, PixelOrigin, Wcs, WcsParams};

const IMAGE: &str = "NAXIS   = 2\n\
    CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\n\
    CRPIX1  = 10.0\nCRPIX2  = 20.0\n\
    CDELT1  = -0.1\nCDELT2  = 0.1\n\
    CRVAL1  = 83.0\nCRVAL2  = 22.0\n";

fn parse(text: &str, options: &ParseOptions) -> WcsHeader {
    WcsHeader::parse(&cards(text), options).unwrap()
}

fn output(name: &str) -> String {
    std::fs::read_to_string(wcslib_test_file(name)).unwrap()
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
        let wcs = params.unwrap().set().unwrap();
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
    for (representation, params) in header.iter() {
        let wcs = params.unwrap().set().unwrap();
        let written = wcs.to_header(&WriteOptions::new()).unwrap();
        let copy = parse(&written);
        assert_eq!(copy.rejected(), []);
        assert_eq!(copy.representations(), std::slice::from_ref(representation));
        let copy = copy.iter().next().unwrap().1.unwrap().set().unwrap();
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
    let world = wcs
        .pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
        .unwrap();
    assert_eq!(world.status, [0; 3]);
    assert_eq!(
        copy.pixel_to_world(&pixels, PixelOrigin::FitsOneBased)
            .unwrap(),
        world
    );
    assert_eq!(copy.ctype(), wcs.ctype());
    assert_eq!(copy.cunit(), wcs.cunit());
    assert_eq!(copy.wcsname(), wcs.wcsname());
}

/// `tpih1.c`: an image header with three representations.
#[test]
fn image_header_of_wcslib() {
    // The program accepts all extensions. PROJPn needs the fixes.
    let mut cards = without_comments("pih.keyrec");
    let mut flags = ParseFlags::ALL;
    if cfg!(not(wcslib_fixes)) {
        cards.retain(|card| !card.starts_with(b"PROJP"));
        flags = flags.without(ParseFlags::PROJP);
    }
    let header = WcsHeader::parse(&cards, &ParseOptions::relaxed().flags(flags)).unwrap();
    let expected = output("tpih1.out");

    let keys: String = header.alternates().map(char::from).collect();
    assert_eq!(keys, " AI");
    check_rejected(&header, &expected);
    check_other_cards(&header, &expected);
    check_values(&header, &expected);
    check_round_trip(&header, |cards| {
        WcsHeader::parse(cards, &ParseOptions::strict()).unwrap()
    });
}

/// The test headers with distortions: SIP, the sequent polynomials, and those
/// that are written as TPD.
#[cfg(wcslib_fixes)]
#[test]
fn distorted_headers_keep_their_transform() {
    for name in ["SIP", "SIPTPV", "TPV7", "DSS", "TNX", "ZPX"] {
        let cards = keyrec_cards(&format!("{name}.keyrec"));
        let header = WcsHeader::parse(&cards, &ParseOptions::relaxed()).unwrap();
        assert!(!header.representations().is_empty());
        check_round_trip(&header, |cards| {
            WcsHeader::parse(cards, &ParseOptions::relaxed()).unwrap()
        });
    }
}

/// `twcslint`: every way to get a card of an image header rejected.
#[test]
fn rejected_cards_of_wcslib() {
    let header =
        WcsHeader::parse(&keyrec_cards("wcslint.keyrec"), &ParseOptions::strict()).unwrap();
    check_rejected(&header, &output("twcslint.out"));
}

/// `tbth1.c`: image arrays and a pixel list in one table.
#[cfg(wcslib_fixes)]
#[test]
fn table_header_of_wcslib() {
    let cards = without_comments("bth.keyrec");
    let header = WcsHeader::parse_table(&cards, &ParseOptions::relaxed()).unwrap();
    let expected = output("tbth1.out");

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

    // The lookups find the same structs.
    assert_eq!(header.params(' ').unwrap().naxis(), 4);
    assert_eq!(
        header.image_array_params(77, 'B').unwrap().alternate_key(),
        'B'
    );
    assert_eq!(header.pixel_list_params('P').unwrap().naxis(), 3);
    assert_eq!(
        header.image_array_params(77, 'I').err(),
        Some(Error::NoAlternateWcs('I'))
    );
    assert_eq!(
        header.pixel_list_params(' ').err(),
        Some(Error::NoPrimaryWcs)
    );

    // Keywords of image headers are not standard in a table.
    check_round_trip(&header, |cards| {
        WcsHeader::parse_table(
            cards,
            &ParseOptions::standard().flags(ParseFlags::INHERIT_ALL),
        )
        .unwrap()
    });
}

#[cfg(wcslib_fixes)]
#[test]
fn selects_columns_and_keyword_types_of_a_table() {
    let cards = without_comments("bth.keyrec");
    let count = |types, columns| {
        let options = ParseOptions::relaxed()
            .keyword_types(types)
            .columns(columns);
        let header = WcsHeader::parse_table(&cards, &options)?;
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
            Err(Error::InvalidArgument(_))
        ));
    }
}

/// The primary pixel list is not the first representation of this header, and
/// the image arrays inherit parameters.
#[cfg(wcslib_fixes)]
#[test]
fn table_with_primary_pixel_list_and_inherited_parameters() {
    let header = WcsHeader::parse_table(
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

#[cfg(not(wcslib_fixes))]
#[test]
fn table_headers_need_the_fixes() {
    assert_eq!(
        WcsHeader::parse_table(&cards("TFIELDS = 1"), &ParseOptions::default()).err(),
        Some(Error::UnsupportedHeader("binary table headers"))
    );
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

    let mut rows = vec![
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
    ];
    if cfg!(wcslib_fixes) {
        rows.push(("PROJP1  = 1.0", [Rejected, Ignored, Accepted, Rejected]));
    }
    #[cfg(not(wcslib_fixes))]
    assert_eq!(
        WcsHeader::parse(&cards("PROJP1  = 1.0"), &ParseOptions::relaxed()).err(),
        Some(Error::UnsupportedHeader("PROJPn parameters"))
    );
    for (card, expected) in rows {
        let header = format!("{IMAGE}CTYPE1A = 'X'\n{card}");
        let options = [
            ParseOptions::strict(),
            ParseOptions::standard(),
            ParseOptions::relaxed(),
            ParseOptions::default(),
        ];
        // Without the fixes, all extensions include a refused one.
        let options = options.map(|options| {
            if options == ParseOptions::relaxed() && cfg!(not(wcslib_fixes)) {
                options.flags(ParseFlags::ALL.without(ParseFlags::PROJP))
            } else {
                options
            }
        });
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
        let short = Wcs::from_fits_cards(&cards(&header)).map(|_| ());
        let accepted = if expected[3] == Accepted {
            Ok(())
        } else {
            Err(Error::RejectedWcsCards(1))
        };
        assert_eq!(short, accepted, "{card}");
    }
}

#[test]
fn header_without_wcs_has_no_representation() {
    let plain = "SIMPLE  = T\nBITPIX  = 8\nNAXIS   = 2\nNAXIS1  = 5\nNAXIS2  = 5\nEND";
    let header = parse(plain, &ParseOptions::default());
    assert_eq!(header.representations(), []);
    assert_eq!(header.other_cards(), cards(plain));
    assert_eq!(header.wcs(' ').err(), Some(Error::NoPrimaryWcs));
    assert_eq!(header.wcs('B').err(), Some(Error::NoAlternateWcs('B')));
    assert_eq!(header.wcs('b').err(), Some(Error::InvalidWcsKey('b')));
    assert_eq!(
        WcsParams::from_fits_cards(&cards(plain)).err(),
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

#[cfg(wcslib_fixes)]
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
    let wcs = params.set().unwrap();

    let (end, other) = header.other_cards().split_last().unwrap();
    let mut cards = other.to_vec();
    cards.extend(wcs.to_header(&WriteOptions::new()).unwrap());
    cards.push(*end);
    let copy = Wcs::from_fits_cards(&cards).unwrap();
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
    let wcs = params.set().unwrap();

    let value = |options: WriteOptions, keyword: &str| {
        let header = wcs.to_header_string(&options).unwrap();
        assert_eq!(header.len() % 80, 0);
        let start = header.find(keyword).unwrap() + 10;
        header[start..start + 25]
            .split('/')
            .next()
            .unwrap()
            .trim()
            .to_owned()
    };
    let digits = |digits| WriteOptions::new().significant_digits(digits);
    assert_eq!(
        value(WriteOptions::new(), "CRVAL1").parse(),
        Ok(100.0 / 3.0)
    );
    assert_eq!(value(WriteOptions::new(), "PC1_2").parse(), Ok(1e-9 / 3.0));
    assert_eq!(value(digits(12), "CRVAL1"), "33.3333333333");
    assert_eq!(
        value(digits(12).exponent(true), "CRVAL1"),
        "3.333333333333E+01"
    );
    let readable: f64 = value(WriteOptions::new().readable(), "PC1_2")
        .parse()
        .unwrap();
    assert!((readable - 1e-9 / 3.0).abs() < 1e-14 && readable != 1e-9 / 3.0);
    for invalid in [0, 11, 18] {
        assert!(matches!(
            wcs.to_header(&digits(invalid)),
            Err(Error::InvalidArgument(_))
        ));
    }
}

/// The same WCS for an image and for columns of a table.
#[test]
fn column_numbers_choose_the_form_of_the_header() {
    let mut params = WcsParams::from_fits_cards(&cards(IMAGE)).unwrap();
    let keywords = |params: &WcsParams| {
        let cards = params
            .clone()
            .set()
            .unwrap()
            .to_header(&WriteOptions::new())?;
        Ok::<String, Error>(cards.iter().map(|card| text(&card[..8])).collect())
    };
    assert!(keywords(&params).unwrap().contains("CTYPE1  "));
    params.set_colax(&[Some(3), Some(14)]).unwrap();
    assert!(keywords(&params).unwrap().contains("TCTY14  "));
    params.set_colax(&[None, Some(14)]).unwrap();
    assert!(matches!(keywords(&params), Err(Error::InvalidArgument(_))));
    params.set_colnum(Some(7)).unwrap();
    assert!(keywords(&params).unwrap().contains("1CTY7   "));
}

/// The long forms of keywords in a table.
#[cfg(wcslib_fixes)]
#[test]
fn write_flags_choose_the_keywords_of_tables() {
    let header =
        WcsHeader::parse_table(&without_comments("bth.keyrec"), &ParseOptions::relaxed()).unwrap();
    let wcs = header.pixel_list_params('P').unwrap().set().unwrap();
    let keywords = |flags| -> Vec<String> {
        wcs.to_header(&WriteOptions::new().flags(flags))
            .unwrap()
            .iter()
            .map(|card| text(&card[..8]).trim_end().to_owned())
            .collect()
    };
    let (standard, all) = (keywords(WriteFlags::NONE), keywords(WriteFlags::ALL));
    for (short, long) in [
        ("TCTY8P", "TCTYP8P"),
        ("TP8_9P", "TPC8_9P"),
        ("TWCS8P", "WCSN8P"),
    ] {
        assert!(
            standard.iter().any(|keyword| keyword == short),
            "{short} in {standard:?}"
        );
        assert!(
            all.iter().any(|keyword| keyword == long),
            "{long} in {all:?}"
        );
    }
    let safe = keywords(WriteFlags::SAFE);
    assert!(safe.iter().any(|keyword| keyword == "TCTYP8P"));
    assert!(safe.iter().any(|keyword| keyword == "TWCS8P"));
}

#[test]
fn quotes_in_text_survive_or_are_refused() {
    let mut params = WcsParams::new(1).unwrap();
    params.set_wcsname("Barnard's star").unwrap();
    let wcs = params.clone().set().unwrap();
    let copy = Wcs::from_fits_cards(&wcs.to_header(&WriteOptions::new()).unwrap()).unwrap();
    assert_eq!(copy.wcsname(), "Barnard's star");

    params.set_wcsname(&"'".repeat(68)).unwrap();
    assert!(matches!(
        params.set().unwrap().to_header(&WriteOptions::new()),
        Err(Error::InvalidArgument(_))
    ));
}

/// `tfitshdr.c`: all types of values and syntax errors.
#[test]
fn keyword_records_of_wcslib() {
    let options = ParseOptions::standard();
    let cards = keyrec_cards("fitshdr.keyrec");
    let header = WcsHeader::parse(&cards, &options);
    // The header has cards after END, which the WCS parser refuses.
    assert!(matches!(header, Err(Error::InvalidCard(_))));

    let records = fits_records(&cards).unwrap();
    let expected = output("tfitshdr.out");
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
