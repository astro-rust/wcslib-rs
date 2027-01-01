#![cfg(not(target_family = "wasm"))]

use std::{collections::BTreeSet, env, process::Command};

use wcslib_rust::error::CoordinateError;
use wcslib_rust::header::{ParseOptions, WcsHeader};
use wcslib_rust::{CelestialWcs, Error, PixelOrigin};

const SKY_TOLERANCE_DEG: f64 = 1e-8;
const PIXEL_TOLERANCE: f64 = 1e-6;
// WCSLIB 8.10: C/prj.c, prj_codes.
const PROJECTION_CODES: [&str; 28] = [
    "AZP", "SZP", "TAN", "STG", "SIN", "ARC", "ZPN", "ZEA", "AIR", "CYP", "CEA", "CAR", "MER",
    "COP", "COE", "COD", "COO", "SFL", "PAR", "MOL", "AIT", "BON", "PCO", "TSC", "CSC", "QSC",
    "HPX", "XPH",
];

#[test]
#[ignore = "requires local Astropy WCS test data"]
fn matches_astropy_wcs() {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| {
        if cfg!(windows) || env::var_os("VIRTUAL_ENV").is_some() {
            "python".into()
        } else {
            "python3".into()
        }
    });
    let reference = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/astropy/reference.py");
    let output = Command::new(python)
        .arg(reference)
        .output()
        .expect("run reference.py with local Astropy");
    assert!(
        output.status.success(),
        "Astropy reference failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = std::str::from_utf8(&output.stdout).expect("reference emits UTF-8");
    let mut lines = stdout.lines();
    println!("{}", lines.next().expect("Astropy and WCSLIB versions"));

    let mut cases = 0;
    let mut compared_rows = 0;
    let mut map_projections = BTreeSet::new();
    let mut projections = BTreeSet::new();
    while let Some(metadata) = lines.next() {
        let fields = metadata.split_whitespace().collect::<Vec<_>>();
        let [name, kind, key, longitude, latitude, radesys] = fields[..] else {
            panic!("invalid case metadata: {metadata}");
        };
        let is_map = kind == "1";
        let key = match key.as_bytes() {
            [b'-'] => ' ',
            [key @ b'A'..=b'Z'] => char::from(*key),
            _ => panic!("{name}: invalid reference WCS key {key:?}"),
        };
        let hex = lines.next().expect("hex-encoded FITS header");
        let (pairs, remainder) = hex.as_bytes().as_chunks::<2>();
        assert!(remainder.is_empty(), "{name}: odd-length hex header");
        let raw = pairs
            .iter()
            .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
            .collect::<Vec<_>>();
        let wcs =
            alternate(&raw, key).unwrap_or_else(|error| panic!("{name} WCS key {key:?}: {error}"));
        assert_eq!(
            [wcs.longitude_ctype(), wcs.latitude_ctype()],
            [longitude, latitude],
            "{name}"
        );
        assert_eq!(wcs.radesys().unwrap_or("-"), radesys, "{name}");
        let (_, projection) = longitude
            .rsplit_once('-')
            .expect("longitude projection code");
        assert_eq!(latitude.rsplit_once('-').unwrap().1, projection, "{name}");
        if is_map {
            map_projections.insert(projection);
        }
        if name == "synthetic-xph.hdr" {
            assert_eq!(projection, "XPH");
            assert!(!is_map);
        }
        projections.insert(projection);
        for (origin, pixel_tag, sky_tag) in [
            (PixelOrigin::ZeroBased, "p0", "w0"),
            (PixelOrigin::FitsOneBased, "p1", "w1"),
        ] {
            for (to_sky, tag) in [(true, pixel_tag), (false, sky_tag)] {
                let (actual_tag, count) =
                    lines.next().expect("batch header").split_once(' ').unwrap();
                assert_eq!(actual_tag, tag, "{name}");
                let count = count.parse().unwrap();
                assert!(count > 0, "{name} {tag}: empty reference batch");
                let mut points = Vec::with_capacity(count);
                let mut expected = Vec::with_capacity(count);
                for _ in 0..count {
                    let fields = lines
                        .next()
                        .expect("batch row")
                        .split_whitespace()
                        .collect::<Vec<_>>();
                    let [a, b, x, y, mask] = fields[..] else {
                        panic!("{name} {tag}: expected two input axes, two output axes and a mask");
                    };
                    points.push([a.parse().unwrap(), b.parse().unwrap()]);
                    expected.push((
                        [x.parse::<f64>().unwrap(), y.parse::<f64>().unwrap()],
                        mask.parse::<u32>().unwrap(),
                    ));
                }
                let actual = if to_sky {
                    wcs.pixel_to_world(&points, origin)
                } else {
                    wcs.world_to_pixel(&points, origin)
                }
                .unwrap_or_else(|error| panic!("{name} {tag}: {error}"));
                assert_eq!(actual.len(), expected.len(), "{name} {tag}");
                if name == "zpn-hole.hdr" && to_sky {
                    assert_eq!(expected[count - 2].1, 3, "{name} {tag}: hole");
                    assert_eq!(expected[count - 1].1, 0, "{name} {tag}: valid point");
                }
                if is_map && origin == PixelOrigin::FitsOneBased {
                    assert_eq!(expected[0].1, 0, "{name} {tag}: TestMaps reference point");
                }
                if projection == "XPH" {
                    assert!(
                        expected.iter().all(|(_, mask)| *mask == 0),
                        "{name} {tag}: XPH sample left the valid domain"
                    );
                    if to_sky {
                        let [cx, cy] = points[1];
                        for (sx, sy) in [(-1., -1.), (-1., 1.), (1., -1.), (1., 1.)] {
                            let samples = points[2..]
                                .iter()
                                .filter(|&&[x, y]| (x - cx) * sx > 0. && (y - cy) * sy > 0.)
                                .count();
                            assert!(samples >= 4, "{name} {tag}: too few samples in a quadrant");
                        }
                    }
                }
                compared_rows += count;
                for (i, (actual, (want, mask))) in actual.into_iter().zip(expected).enumerate() {
                    if mask != 0 {
                        assert_eq!(
                            actual,
                            Err(CoordinateError::InvalidCoordinate {
                                fits_axis_mask: mask
                            }),
                            "{name} {tag} row {i}"
                        );
                        continue;
                    }
                    let actual =
                        actual.unwrap_or_else(|error| panic!("{name} {tag} row {i}: {error}"));
                    assert!(
                        actual.into_iter().chain(want).all(f64::is_finite),
                        "{name} {tag} row {i}: non-finite result {actual:?} vs {want:?}"
                    );
                    let (error, tolerance) = if to_sky {
                        (sky_error_deg(actual, want), SKY_TOLERANCE_DEG)
                    } else {
                        (max_axis_error(actual, want), PIXEL_TOLERANCE)
                    };
                    assert!(
                        error <= tolerance,
                        "{name} {tag} row {i}: {actual:?} vs {want:?}"
                    );
                    if is_map && i == 0 && origin == PixelOrigin::FitsOneBased {
                        let (point, tolerance) = if to_sky {
                            ([285., -66.25], 0.15)
                        } else {
                            ([97., 97.], 1.5)
                        };
                        assert!(
                            max_axis_error(actual, point) < tolerance,
                            "{name} {tag}: Astropy TestMaps gate"
                        );
                    }
                }
            }
        }
        if !is_map {
            // The real all-space tail was accepted above. A nonblank replacement must fail.
            let (cards, remainder) = raw.as_chunks::<80>();
            assert!(remainder.is_empty(), "{name}: partial card");
            let end = cards
                .iter()
                .position(|card| &card[..3] == b"END" && card[3..].iter().all(|byte| *byte == b' '))
                .unwrap();
            assert!(
                end + 1 < cards.len(),
                "{name}: expected physical FITS padding"
            );
            assert!(
                cards[end + 1..].iter().flatten().all(|byte| *byte == b' '),
                "{name}: expected all-space tail"
            );
            let mut corrupted = raw;
            corrupted[(end + 1) * 80..(end + 1) * 80 + 7].copy_from_slice(b"COMMENT");
            assert_eq!(
                alternate(&corrupted, key).err(),
                Some(Error::InvalidCard(end + 1)),
                "{name}: nonblank padding card"
            );
        }
        cases += 1;
    }
    assert_eq!(cases, 33, "conformance header count");
    assert_eq!(
        map_projections.len(),
        27,
        "Astropy TestMaps projection count"
    );
    assert_eq!(
        projections,
        BTreeSet::from(PROJECTION_CODES),
        "projection input coverage"
    );
    println!(
        "Input coverage: {cases} headers, {} distinct projections, {compared_rows} compared rows",
        projections.len()
    );
}

fn alternate(header: &[u8], key: char) -> Result<CelestialWcs, Error> {
    WcsHeader::parse_bytes(header, &ParseOptions::default())?
        .wcs(key)?
        .try_into()
}

fn max_axis_error(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).abs().max((a[1] - b[1]).abs())
}

fn sky_error_deg(a: [f64; 2], b: [f64; 2]) -> f64 {
    let delta_lon = ((a[0] - b[0] + 180.).rem_euclid(360.) - 180.).to_radians();
    let (a_lat, b_lat) = (a[1].to_radians(), b[1].to_radians());
    let half = ((a_lat - b_lat) * 0.5).sin().powi(2)
        + a_lat.cos() * b_lat.cos() * (delta_lon * 0.5).sin().powi(2);
    (2. * half.clamp(0., 1.).sqrt().asin()).to_degrees()
}
