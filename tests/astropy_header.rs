//! Opt-in comparison of parsed and written headers with Astropy.
//!
//! Both call WCSLIB, so this checks the wrapper. Run with
//! `uv run --locked cargo test --locked --test astropy_header -- --ignored --nocapture`.
#![cfg(not(target_family = "wasm"))]

use std::{env, process::Command};

use wcslib::header::{Location, ParseOptions, WcsHeader, WriteFlags, WriteOptions};

/// One representation found by Astropy: key, axis count, column number of an
/// image array, column numbers of a pixel list, and the written header.
struct Expected<'a> {
    key: char,
    naxis: usize,
    location: Location,
    header: &'a str,
}

fn from_hex(hex: &str) -> Vec<u8> {
    let (pairs, rest) = hex.as_bytes().as_chunks::<2>();
    assert!(rest.is_empty());
    pairs
        .iter()
        .map(|pair| u8::from_str_radix(str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn expected(line: &str) -> Option<Expected<'_>> {
    let fields: Vec<&str> = line.strip_prefix("wcs ")?.split(' ').collect();
    let [key, naxis, column, columns, header] = fields[..] else {
        panic!("unexpected line: {line}");
    };
    let columns: Vec<usize> = columns.split(',').map(|n| n.parse().unwrap()).collect();
    let location = match column.parse().unwrap() {
        0 if columns[0] == 0 => Location::Image,
        0 => Location::PixelList { columns },
        column => Location::ImageArray { column },
    };
    Some(Expected {
        key: key.replace('-', " ").parse().unwrap(),
        naxis: naxis.parse().unwrap(),
        location,
        header,
    })
}

/// The cards without WCSLIB's comment, which has its version number, without
/// blank cards, and without the degree of a missing inverse SIP polynomial,
/// which the WCSLIB of Astropy writes as zero. That version also has another
/// unit in the comment of RESTWAV.
fn comparable(header: &[u8]) -> Vec<&str> {
    header
        .as_chunks::<80>()
        .0
        .iter()
        .map(|card| str::from_utf8(card).unwrap())
        .filter(|card| !card.starts_with("COMMENT") && !card.trim().is_empty())
        .filter(|card| !(card[1..].starts_with("P_ORDER=") && card[10..30].trim() == "0"))
        .map(|card| match card.split_once('/') {
            Some((value, _)) if card.starts_with("RESTWAV") => value,
            _ => card,
        })
        .collect()
}

/// The event list of Chandra with its cards in their own order: `DATE-OBS`, which
/// needs a flag, comes before keywords that are always inherited, note 5 of
/// `wcshdr.h`. The WCSLIB of Astropy does not read those.
fn check_inherited_keywords(raw: &[u8]) {
    let header = WcsHeader::parse_table_bytes(raw, &ParseOptions::default()).unwrap();
    let rejected: Vec<_> = header
        .rejected()
        .iter()
        .map(|rejected| rejected.card[..8].trim_end())
        .collect();
    assert_eq!(rejected, ["DATE-OBS", "MJD-OBS", "RADESYS"]);

    let list = header.pixel_list_params(' ').unwrap();
    let time = list.time_keywords();
    assert_eq!((time.dateobs.as_str(), time.mjdobs), ("", None));
    assert_eq!(time.dateend, "2000-07-07T15:27:29");
    assert_eq!((time.timesys.as_str(), time.timeunit.as_str()), ("TT", "s"));
    assert_eq!((time.timepixr, time.timedel), (Some(0.5), Some(0.94104)));
    assert_eq!(time.tstart, Some(7.934_911_592_260_6e7));
    assert_eq!(time.tstop, Some(7.937_084_951_090_7e7));
}

#[test]
#[ignore = "requires local Astropy WCS test data"]
fn matches_astropy_headers() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/header.py");
    let output = Command::new(python).arg(script).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = String::from_utf8(output.stdout).unwrap();

    let write = WriteOptions::new().flags(WriteFlags::SAFE);
    let (mut headers, mut found, mut written) = (0, 0, 0);
    for block in output.split("header ").skip(1) {
        let (first, rest) = block.split_once('\n').unwrap();
        let fields: Vec<&str> = first.split(' ').collect();
        let [name, table, rejected, raw] = fields[..] else {
            panic!("unexpected line: {first}");
        };
        let raw = from_hex(raw);
        let parse = |options| match table {
            "1" => WcsHeader::parse_table_bytes(&raw, &options),
            _ => WcsHeader::parse_bytes(&raw, &options),
        };
        headers += 1;
        let header =
            parse(ParseOptions::default()).unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(header.rejected().len().to_string(), rejected, "{name}");

        let (standard, relaxed) = rest.split_once("found 1\n").unwrap();
        for (options, lines) in [
            (ParseOptions::standard(), standard),
            (ParseOptions::relaxed(), relaxed),
        ] {
            let header = parse(options).unwrap();
            let expected: Vec<_> = lines.lines().filter_map(expected).collect();
            assert_eq!(header.representations().len(), expected.len(), "{name}");
            for ((representation, params), expected) in header.iter().zip(expected) {
                let params = params.unwrap();
                assert_eq!(char::from(representation.alternate), expected.key, "{name}");
                assert_eq!(representation.location, expected.location, "{name}");
                assert_eq!(params.naxis(), expected.naxis, "{name}");
                found += 1;
                let wcs = match params.into_wcs() {
                    Ok(wcs) => wcs,
                    Err(error) => {
                        assert_eq!(expected.header, "-", "{name}: {error}");
                        continue;
                    }
                };
                let text = wcs.to_header_string_with(&write).unwrap();
                let reference = from_hex(expected.header);
                let (actual, reference) = (comparable(text.as_bytes()), comparable(&reference));
                let first = actual.iter().zip(&reference).find(|(a, b)| a != b);
                assert_eq!(first, None, "{name}");
                assert_eq!(actual.len(), reference.len(), "{name}");
                written += 1;
            }
        }
    }
    let original = output.lines().find_map(|line| {
        line.strip_prefix("original chandra-pixlist-wcs.hdr ")
            .map(from_hex)
    });
    check_inherited_keywords(&original.unwrap());
    println!("{headers} headers, {found} representations, {written} written headers");
    assert!(headers > 40 && written > 90);
}
