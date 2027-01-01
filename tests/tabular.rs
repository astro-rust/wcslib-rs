//! `tab.h` and `-TAB` headers against WCSLIB's own tests and analytic values.

mod common;

use std::collections::BTreeSet;

use common::cards;
use wcslib::error::{ErrorKind, Unsupported};
use wcslib::fix::{FixOptions, Fixer};
use wcslib::header::{ParseOptions, WcsHeader};
use wcslib::tabular::{TableAxis, Tabular};
use wcslib::{CelestialWcs, Error, Wcs, WcsParams};

/// Closure tolerance of WCSLIB's `ttab1.c`.
const TOLERANCE: f64 = 1e-8;

fn assert_closes(table: &Tabular, x: &[f64]) -> Vec<f64> {
    let world = table.intermediate_to_world(x).unwrap();
    let back = table.world_to_intermediate(world.values()).unwrap();
    assert!(world.all_valid() && back.all_valid());
    for (x, back) in x.iter().zip(back.values()) {
        assert!((x - back).abs() <= TOLERANCE, "{x} became {back}");
    }
    world.into_values()
}

// First part of ttab1.c.
#[test]
fn one_axis_without_index_closes() {
    let coords = [
        101.0, 102.0, 104.0, 107.0, 111.0, 116.0, 122.0, 129.0, 137.0, 146.0,
    ];
    let table = Tabular::new(&[TableAxis::new(10)], &coords).unwrap();
    let nodes: Vec<f64> = (1..=10).map(f64::from).collect();
    assert_eq!(assert_closes(&table, &nodes), coords);
    let between = assert_closes(&table, &[0.5, 1.1, 2.5, 4.7, 8.125, 10.5]);
    for (value, expected) in between
        .iter()
        .zip([100.5, 101.1, 103.0, 109.8, 130.0, 150.5])
    {
        assert!((value - expected).abs() < 1e-12);
    }

    let world = table.intermediate_to_world(&[0.0, 11.0, 1.0]).unwrap();
    assert_eq!(common::bits(world.status()), [1, 1, 0]);
    assert!(world.values()[0].is_nan() && world.values()[1].is_nan());
    let x = table
        .world_to_intermediate(&[0.0, 200.0, f64::NAN])
        .unwrap();
    assert_eq!(common::bits(x.status()), [1, 1, 1]);
}

// Second part of ttab1.c: the table of WCS Paper III, section 6.2.3.
const TIME_INDEX: [f64; 8] = [0.0, 1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0];
const TIME_COORDS: [f64; 8] = [
    1997.84512, 1997.84631, 1993.28451, 1993.28456, 2001.59234, 2001.59239, 2002.18265, 2002.18301,
];

#[test]
fn one_axis_with_index() {
    let table = Tabular::new(&[TableAxis::with_index(TIME_INDEX)], &TIME_COORDS).unwrap();
    let e = 1e-3;
    let pixels = [
        0.5 + e,
        1.0,
        1.5 - e,
        1.5 + e,
        2.0,
        2.5 - e,
        2.5 + e,
        3.0,
        3.5 - e,
        3.5 + e,
        4.0,
        4.5 - e,
    ];
    let x = pixels.map(|pixel| pixel - 0.5);
    let world = table.intermediate_to_world(&x).unwrap();
    for (x, world) in x.iter().zip(world.values()) {
        let bin = 2 * *x as usize;
        let expected = TIME_COORDS[bin] + x.fract() * (TIME_COORDS[bin + 1] - TIME_COORDS[bin]);
        assert!((world - expected).abs() < 1e-9);
    }
    assert_closes(&table, &x);
}

#[test]
fn indexed_tables_extrapolate_and_handle_constant_intervals() {
    let axis = TableAxis::with_index([1.0, 2.0, 3.0]);
    let table = Tabular::new(&[axis], &[5.0, 6.0, 8.0]).unwrap();
    let world = assert_closes(&table, &[0.7, 3.3]);
    assert!((world[0] - 4.7).abs() < 1e-12 && (world[1] - 8.6).abs() < 1e-12);
    let bins = [TableAxis::with_index([1.0, 2.0, 2.0, 3.0])];
    let table = Tabular::new(&bins, &[5.0, 6.0, 7.0, 7.0]).unwrap();
    let x = table.world_to_intermediate(&[7.0]).unwrap();
    assert_eq!(x.get(0), Some(Ok(&[2.0][..])));
}

/// What the forward transform extrapolates, the inverse accepts.
#[test]
fn index_vectors_of_any_direction_and_spacing_close() {
    for index in [
        [1.0, 2.0, 3.0],
        [3.0, 2.0, 1.0],
        [10.0, 30.0, 70.0],
        [70.0, 30.0, 10.0],
    ] {
        for coords in [[5.0, 6.0, 8.0], [8.0, 6.0, 5.0]] {
            let table = Tabular::new(&[TableAxis::with_index(index)], &coords).unwrap();
            // Nearly half an interval beyond both ends, and a point inside.
            let first = index[0] - 0.49 * (index[1] - index[0]);
            let last = index[2] + 0.49 * (index[2] - index[1]);
            assert_closes(
                &table,
                &[first, index[0], 0.5 * (index[0] + index[1]), index[2], last],
            );
        }
    }
}

// Third part of ttab1.c.
#[test]
fn two_axes_with_index_close() {
    let (k1, k2) = (32_u32, 16_u32);
    let vector = |length: u32| (0..length).map(f64::from).collect::<Vec<_>>();
    let axes = [
        TableAxis::with_index(vector(k1)).reference(4.0),
        TableAxis::with_index(vector(k2)).reference(-1.0),
    ];
    let z = 1.0 / f64::from((k1 - 1) * (k2 - 1));
    let coords: Vec<f64> = (0..k2)
        .flat_map(|j| (0..k1).map(move |i| (f64::from(i), f64::from(j))))
        .flat_map(|(i, j)| {
            let rest = f64::from(k1) - i - 1.0;
            [3.0 * i * j * z, -rest * j * z + 0.01 * i]
        })
        .collect();
    let table = Tabular::new(&axes, &coords).unwrap();
    let x: Vec<f64> = (0..11)
        .flat_map(|i| (0..11).map(move |j| (f64::from(i), f64::from(j))))
        .flat_map(|(i, j)| [i * 3.1 - 4.0, j * 1.5 + 1.0])
        .collect();
    assert_closes(&table, &x);

    let outside = [-5.0, 1.0, 0.0, 0.0, 31.0, 1.0, 0.0, 17.0];
    let world = table.intermediate_to_world(&outside).unwrap();
    assert_eq!(common::bits(world.status()), [3; 4]);
    let outside = [-1.0, 0.0, 0.0, -2.0, 4.0, 0.0, 0.0, 1.0];
    let x = table.world_to_intermediate(&outside).unwrap();
    assert_eq!(common::bits(x.status()), [3; 4]);
    let x = table.world_to_intermediate(&[f64::NAN, 0.0]).unwrap();
    assert_eq!(common::bits(x.status()), [1]);
}

/// A valid row is finite, also in an element that no table axis uses.
#[test]
fn an_unused_element_must_be_finite_too() {
    let table = Tabular::new(&[TableAxis::new(3).element(1)], &[0.0, 1.0, 2.0]).unwrap();
    let world = table
        .intermediate_to_world(&[f64::NAN, 1.0, 7.0, 2.0])
        .unwrap();
    assert_eq!(common::bits(world.status()), [0b01, 0]);
    assert!(world.values()[..2].iter().all(|value| value.is_nan()));
    assert_eq!(world.get(1), Some(Ok(&[7.0, 1.0][..])));
}

// More rows than one call into WCSLIB takes.
#[test]
fn large_batches_keep_their_order() {
    let table = Tabular::new(&[TableAxis::new(2)], &[10.0, 20.0]).unwrap();
    let mut x: Vec<f64> = (0..5000).map(|row| 1.0 + f64::from(row) / 5000.0).collect();
    x[4500] = 9.0;
    x[4600] = f64::NAN;
    let world = table.intermediate_to_world(&x).unwrap();
    for (row, (x, world_x)) in x.iter().zip(world.values()).enumerate() {
        if row == 4500 || row == 4600 {
            assert!(world.status()[row].bits() == 1 && world_x.is_nan());
        } else {
            assert!(world.status()[row].is_valid());
            assert!((world_x - 10.0 * x).abs() < 1e-12);
        }
    }
}

#[test]
fn tables_copy_and_compare() {
    let axes = [
        TableAxis::new(2).element(1).reference(1.0),
        TableAxis::with_index([3.0, 1.0]).element(0).reference(2.0),
    ];
    let coords = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, f64::NAN];
    let table = Tabular::new(&axes, &coords).unwrap();
    let copy = table.clone();
    assert_eq!(copy, table);
    assert_eq!(copy.axes(), axes);
    assert_eq!(copy.coordinates()[..7], coords[..7]);
    drop(table);

    let mut shifted = coords;
    shifted[2] = 1.01;
    let shifted = Tabular::new(&axes, &shifted).unwrap();
    assert!(shifted.approx_eq(&copy, 0.011) && !shifted.approx_eq(&copy, 0.009));
    assert_ne!(shifted, copy);
    assert!(copy.describe().unwrap().contains("K: "));

    // Moves in x at element 1 change world element 0 along the first axis.
    let world = copy.intermediate_to_world(&[1.0, 0.5]).unwrap();
    assert_eq!(world.get(0), Some(Ok(&[0.0, 0.5][..])));
}

#[test]
fn invalid_tables_are_refused() {
    let refused = |axes: &[TableAxis], coords: &[f64]| {
        matches!(
            Tabular::new(axes, coords),
            Err(Error::InvalidArgument { .. })
        )
    };
    assert!(refused(&[], &[]));
    assert!(refused(&[TableAxis::new(0)], &[]));
    assert!(refused(&[TableAxis::new(2)], &[1.0]));
    assert!(refused(
        &[TableAxis::new(usize::MAX), TableAxis::new(3)],
        &[1.0]
    ));
    assert!(refused(
        &[TableAxis::with_index([1.0, 3.0, 2.0])],
        &[1.0, 2.0, 3.0]
    ));
    assert!(refused(&[TableAxis::with_index([1.0, 1.0])], &[1.0, 2.0]));
    assert!(refused(
        &[TableAxis::with_index([1.0, f64::NAN, 2.0])],
        &[1.0, 2.0, 3.0]
    ));
    assert!(refused(&[TableAxis::new(2)], &[1.0, f64::INFINITY]));
    assert!(refused(&[TableAxis::with_index([f64::INFINITY])], &[1.0]));
    assert!(!refused(&[TableAxis::with_index([3.0])], &[1.0]));
    assert!(refused(&[TableAxis::new(1).reference(f64::NAN)], &[1.0]));
    let same = [TableAxis::new(1).element(0), TableAxis::new(1).element(0)];
    assert!(refused(&same, &[1.0, 2.0]));
}

// Tables of a FITS header ----------------------------------------------------

/// The cards of a WCS whose tables have inconsistent axis numbers, and one
/// with a parameter that has no axis number.
const INCONSISTENT: [&str; 4] = [
    "CTYPE1  = 'WAVE-TAB'\nPS1_0   = 'T'\nPS1_1   = 'C'\nPV1_3   = 2",
    "CTYPE1  = 'WAVE-TAB'\nCTYPE2  = 'STOK-TAB'\nPS1_0   = 'T'\nPS1_1   = 'C'\nPV1_3   = 1\n\
     PS2_0   = 'T'\nPS2_1   = 'C'\nPV2_3   = 0",
    "CTYPE1  = 'WAVE-TAB'\nCTYPE2  = 'STOK-TAB'\nPS1_0   = 'T'\nPS1_1   = 'C'\n\
     PS2_0   = 'T'\nPS2_1   = 'C'",
    "CTYPE1  = 'WAVE-TAB'\nPS1_0   = 'T'\nPS1_1   = 'C'\nPROJP1  = 2.0",
];

#[test]
fn inconsistent_table_parameters_are_errors() {
    for text in INCONSISTENT {
        let cards = cards(&format!("NAXIS   = 2\n{text}"));
        let bytes = cards.concat();
        for error in [
            WcsParams::from_header_cards(&cards).unwrap_err(),
            WcsParams::from_header_bytes(&bytes).unwrap_err(),
            Wcs::from_header_cards(&cards).unwrap_err(),
            Wcs::from_header_bytes(&bytes).unwrap_err(),
            CelestialWcs::from_header_cards(&cards).err().unwrap(),
            CelestialWcs::from_header_bytes(&bytes).err().unwrap(),
        ] {
            assert!(
                matches!(&error, Error::Library(error) if error.kind == ErrorKind::InvalidTable)
                    || matches!(error, Error::RejectedWcsCards { count: 1, .. }),
                "{error}"
            );
        }
    }
}

mod header {
    use super::*;
    use common::{keyrec_cards, wcslib_test_text};
    use wcslib::PixelOrigin;
    use wcslib::keywords::{PsCard, PvCard};
    use wcslib::tabular::{TableArray, TableData, TableRequest};

    /// The arrays that WCSLIB's `twcstab.c` writes to its FITS file.
    fn twcstab_array(request: &TableRequest) -> Result<TableData, Error> {
        const K1: usize = 70;
        const K2: usize = 40;
        assert_eq!((request.extname.as_str(), request.row), ("WCS-TABLE", 1));
        let values = match (request.extver, request.column.as_str()) {
            (1, "CelCoords") => {
                let mut state = 137_u64;
                let mut uniform = || {
                    state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                    (state % (1 << 30)) as f64 / f64::from((1 << 30) - 1)
                };
                let mut values = Vec::new();
                for k2 in 0..K2 {
                    for k1 in 0..K1 {
                        let radius = (-2.0 * uniform().ln()).sqrt();
                        let angle = uniform() * std::f64::consts::TAU;
                        let position = |k: usize, count: usize, center: f64, span: f32| {
                            center + f64::from(span) * (k as f64 / (count as f64 - 1.0) - 0.5)
                        };
                        let span = (5.0 * K2 as f32) / K1 as f32;
                        let noise = [
                            radius * angle.cos() * f64::from(0.10_f32),
                            radius * angle.sin() * f64::from(0.05_f32),
                        ];
                        // The columns are single precision.
                        values.push((position(k1, K1, 150.0, 5.0) + noise[0]) as f32);
                        values.push((position(k2, K2, -30.0, span) + noise[1]) as f32);
                    }
                }
                values.into_iter().map(f64::from).collect()
            }
            (1, "RAIndex") => (0..K1).map(|k| 4.0 * k as f64).collect(),
            (1, "DecIndex") => (0..K2).map(|k| 4.0 * k as f64).collect(),
            (2, "WaveCoord") => vec![
                0.21106114, 0.21076437, 2.0e-6, 2.2e-6, 500.0e-9, 650.0e-9, 1.24e-9, 2.48e-9,
            ],
            (2, "WaveIndex") => vec![0.5, 1.5, 1.5, 2.5, 2.5, 3.5, 3.5, 4.5],
            (2, "TimeCoord") => TIME_COORDS.to_vec(),
            (2, "TimeIndex") => TIME_INDEX.to_vec(),
            other => panic!("unexpected request {other:?}"),
        };
        let shape = match (request.kind, request.dimensions) {
            (TableArray::Index, 1) => vec![values.len()],
            (TableArray::Coordinates, 2) => vec![1, values.len()],
            (TableArray::Coordinates, 3) => vec![2, K1, K2],
            other => panic!("unexpected dimensions {other:?}"),
        };
        Ok(TableData::new(values, shape))
    }

    // twcstab.c, compared with the last lines of twcstab.out.
    #[test]
    fn matches_the_wcslib_table_test() {
        let params = WcsParams::from_header_cards(&keyrec_cards("wcstab.keyrec")).unwrap();
        let requests = params.table_requests();
        let summary: Vec<_> = requests
            .iter()
            .map(|r| (r.fits_axis, r.table_axis, r.column.as_str()))
            .collect();
        assert_eq!(
            summary,
            [
                (1, 0, "CelCoords"),
                (1, 0, "RAIndex"),
                (2, 1, "DecIndex"),
                (3, 0, "WaveCoord"),
                (3, 0, "WaveIndex"),
                (4, 0, "TimeCoord"),
                (4, 0, "TimeIndex"),
            ]
        );
        // Copy a WCS that has a part of its arrays.
        let mut params = params.clone();
        for request in &requests[..2] {
            let data = twcstab_array(request).unwrap();
            params.supply_table(request, &data).unwrap();
        }
        let params = params.clone();
        assert_eq!(params.table_requests(), requests[2..]);
        let wcs = params.into_wcs_with_tables(twcstab_array).unwrap().clone();

        let output = wcslib_test_text("twcstab.out");
        let (_, corners) = output.split_once("Corner world coordinates:").unwrap();
        let mut count = 0;
        for line in corners.lines().skip(2) {
            let numbers: Vec<f64> = line
                .split(|c: char| "(), ->".contains(c) && c != '-')
                .filter_map(|word| word.parse().ok())
                .collect();
            let (pixel, expected) = numbers.split_at(4);
            let world = wcs.pixel_to_world(pixel, PixelOrigin::OneBased).unwrap();
            assert_eq!(common::bits(world.status()), [0]);
            // Half a unit of the last printed digit.
            let tolerance = [5e-4, 5e-4, 5e-6 * expected[2], 5e-6];
            for ((value, expected), tolerance) in world.values().iter().zip(expected).zip(tolerance)
            {
                assert!(
                    (value - expected).abs() <= 1.001 * tolerance,
                    "{line}: {value}"
                );
            }
            count += 1;
        }
        assert_eq!(count, 8);

        // The noise makes the celestial table ambiguous, so close in world.
        let pixel = [100.0, 60.0, 2.25, 1.0];
        let world = wcs.pixel_to_world(&pixel, PixelOrigin::OneBased).unwrap();
        let back = wcs
            .world_to_pixel(world.values(), PixelOrigin::OneBased)
            .unwrap();
        assert_eq!(common::bits(back.status()), [0]);
        let again = wcs
            .pixel_to_world(back.values(), PixelOrigin::OneBased)
            .unwrap();
        for (first, second) in world.values().iter().zip(again.values()) {
            assert!((first - second).abs() < 1e-8);
        }

        let tables = wcs.to_tables().unwrap();
        let widths: Vec<_> = tables.iter().map(Tabular::row_width).collect();
        assert_eq!(widths, [2, 3, 4]);
        assert_eq!(tables[2].coordinates(), TIME_COORDS);
        assert_eq!(
            tables[2].axes()[0],
            TableAxis::with_index(TIME_INDEX).element(3)
        );
    }

    const TWO_TABLES: &str = "\
CTYPE1  = 'RA---TAB'
CTYPE2  = 'DEC--TAB'
CTYPE3  = 'FREQ-TAB'
PS1_0   = 'SKY'
PS2_0   = 'SKY'
PS1_1   = 'COORDS'
PS2_1   = 'COORDS'
PS2_2   = 'INDEX2'
PV1_3   = 2
PV2_3   = 1
PS3_0   = 'SPECTRUM'
PS3_1   = 'FREQUENCY'
PV3_1   = 4.0
PV3_2   = 7
PS3_2   = 'CHANNEL'
CTYPE1A = 'WAVE-TAB'
PS1_0A  = 'OTHER'
PS1_1A  = 'WAVELENGTH'";

    #[test]
    fn supplying_arrays_is_checked() {
        let mut params = WcsParams::from_header_cards(&cards(TWO_TABLES)).unwrap();
        let requests = params.table_requests();
        let [sky, sky_index, spectrum, channel] = &requests[..] else {
            panic!("{requests:?}");
        };
        assert_eq!((sky.fits_axis, sky.table_axis, sky.dimensions), (1, 1, 3));
        assert_eq!((sky_index.fits_axis, sky_index.table_axis), (2, 0));
        assert_eq!(
            (spectrum.extver, spectrum.extlevel, spectrum.table),
            (4, 7, 1)
        );
        assert_eq!((sky.extver, sky.extlevel), (1, 1));

        let error = params.clone().into_wcs().unwrap_err().to_string();
        assert!(
            error.contains("COORDS of SKY") && error.contains("CHANNEL"),
            "{error}"
        );

        let mut refused = |request, values: &[f64], shape: &[usize]| {
            matches!(
                params.supply_table(request, &TableData::new(values, shape)),
                Err(Error::InvalidArgument { .. })
            )
        };
        assert!(refused(channel, &[1.0, 2.0], &[2]));
        assert!(refused(sky, &[0.0; 8], &[2, 4]));
        assert!(refused(sky, &[0.0; 8], &[8]));
        assert!(refused(sky, &[0.0; 8], &[2, 2, 3]));
        assert!(refused(sky, &[0.0; 8], &[4, 2, 1]));
        assert!(!refused(spectrum, &[1.0e9, 2.0e9, 4.0e9], &[3]));
        assert!(refused(spectrum, &[1.0e9, 2.0e9, 4.0e9], &[1, 3]));
        assert!(refused(channel, &[1.0, 2.0], &[2]));
        assert!(refused(channel, &[1.0, 3.0, 2.0], &[3]));
        assert!(!refused(channel, &[10.0, 20.0, 30.0], &[3]));

        // Declination varies along the first table axis.
        let coords = [-10.0, 40.0, 10.0, 40.0, -10.0, 50.0, 10.0, 50.0];
        // Table axis 1 holds the second world coordinate.
        params
            .supply_table(sky, &TableData::new(coords, [2, 2, 2]))
            .unwrap();
        params
            .supply_table(sky_index, &TableData::new([5.0, 7.0], [2]))
            .unwrap();
        let wcs = params.into_wcs().unwrap();
        let pixel = [1.25, 5.5, 25.0];
        let world = wcs.pixel_to_world(&pixel, PixelOrigin::OneBased).unwrap();
        assert_eq!(world.values(), [42.5, -5.0, 3.0e9]);
        let back = wcs
            .world_to_pixel(world.values(), PixelOrigin::OneBased)
            .unwrap();
        for (pixel, back) in pixel.iter().zip(back.values()) {
            assert!((pixel - back).abs() < 1e-8);
        }
        let outside = wcs
            .pixel_to_world(&[3.0, 5.5, 25.0, 1.0, 5.5, 45.0], PixelOrigin::OneBased)
            .unwrap();
        assert_eq!(common::bits(outside.status()), [0b011, 0b100]);

        let alternate = WcsHeader::parse_cards(&cards(TWO_TABLES), &ParseOptions::default())
            .unwrap()
            .params('A')
            .unwrap();
        assert_eq!(alternate.table_requests()[0].extname, "OTHER");
    }

    fn wave_table() -> WcsParams {
        let text = "CTYPE1  = 'WAVE-TAB'\nCRPIX1  = 1\nCRVAL1  = 1\nPS1_0   = 'T'\nPS1_1   = 'C'";
        let mut params = WcsParams::from_header_cards(&cards(text)).unwrap();
        let request = params.table_requests().remove(0);
        params
            .supply_table(&request, &TableData::new([10.0, 20.0, 40.0], [3]))
            .unwrap();
        params
    }

    #[test]
    fn keywords_can_change_after_supplying() {
        let world = |params: WcsParams| {
            let wcs = params.into_wcs().unwrap();
            let world = wcs.pixel_to_world(&[1.0], PixelOrigin::OneBased).unwrap();
            (world.values()[0], wcs)
        };
        let (value, wcs) = world(wave_table());
        assert_eq!(value, 10.0);

        let mut params = wave_table();
        params.set_crval(&[2.0]).unwrap();
        assert_eq!(world(params).0, 20.0);
        let mut params = wcs.to_params().unwrap();
        params.set_crval(&[3.0]).unwrap();
        let (value, wcs) = world(params);
        assert_eq!(value, 40.0);
        assert_eq!(world(wcs.clone().into_params()).0, 40.0);

        // The table still belongs to the axis.
        let mut params = wave_table();
        params.set_ctype(&["WAVE"]).unwrap();
        assert!(params.into_wcs().is_err());
    }

    #[test]
    fn incomplete_or_large_tables_are_refused() {
        let text = "CTYPE1  = 'WAVE-TAB'\nCTYPE2  = 'LINEAR'\nPS1_0   = 'T'\nPS1_1   = 'C'";
        let mut params = WcsParams::from_header_cards(&cards(text)).unwrap();
        let request = params.table_requests().remove(0);
        params
            .supply_table(&request, &TableData::new([1.0, 2.0], [2]))
            .unwrap();
        assert!(params.clone().into_wcs().is_ok());
        params.set_ctype(&["WAVE-TAB", "TIME-TAB"]).unwrap();
        let error = params.into_wcs().unwrap_err().to_string();
        assert!(error.contains("no lookup table"), "{error}");

        let set = |axes: usize| {
            let text: Vec<String> = (1..=axes)
                .map(|i| {
                    format!(
                        "CTYPE{i}  = 'AX{i:02}-TAB'\nPS{i}_0   = 'T'\nPS{i}_1   = 'C'\nPV{i}_3   = {i}"
                    )
                })
                .collect();
            let params = WcsParams::from_header_cards(&cards(&text.join("\n"))).unwrap();
            params.into_wcs_with_tables(|request| {
                let mut shape = vec![1; request.dimensions];
                shape[0] = axes;
                Ok::<_, Error>(TableData::new(vec![0.0; axes], shape))
            })
        };
        assert!(set(8).is_ok());
        assert!(matches!(set(9), Err(Error::Unsupported(_))));
    }

    #[test]
    fn tables_of_a_wcs_built_from_scratch() {
        let mut params = WcsParams::new(1).unwrap();
        params.set_ctype(&["WAVE-TAB"]).unwrap();
        params.set_crval(&[1.0]).unwrap();
        params.set_crpix(&[1.0]).unwrap();
        assert!(params.clone().into_wcs().is_err());
        assert!(params.find_tables().is_err());
        let card = |index, value: &str| PsCard {
            fits_axis: 1,
            index,
            value: value.to_owned(),
        };
        params.set_ps(&[card(0, "TABLE"), card(1, "WAVE")]).unwrap();
        let table_axis = |value| PvCard {
            fits_axis: 1,
            index: 3,
            value,
        };
        params.set_pv(&[table_axis(2.0)]).unwrap();
        assert!(params.find_tables().is_err());
        params.set_pv(&[table_axis(1.0)]).unwrap();
        params.find_tables().unwrap();
        params.find_tables().unwrap();
        let wcs = params
            .into_wcs_with_tables(|_| Ok::<_, Error>(TableData::new(vec![1.0, 3.0], vec![2])))
            .unwrap();
        let world = wcs.pixel_to_world(&[1.5], PixelOrigin::OneBased).unwrap();
        assert_eq!(world.values(), [2.0]);
    }

    fn one_table() -> WcsParams {
        let text = "CTYPE1  = 'WAVE-TAB'\nCRVAL1  = 1.0\nPS1_0   = 'T'\nPS1_1   = 'C'";
        WcsParams::from_header_cards(&cards(text)).unwrap()
    }

    fn parameter(index: usize, value: &str) -> PsCard {
        PsCard {
            fits_axis: 1,
            index,
            value: value.to_owned(),
        }
    }

    /// A table follows its parameters, whether these change before or after
    /// the arrays are supplied.
    #[test]
    fn changed_parameters_discard_the_arrays() {
        let version = PvCard {
            fits_axis: 1,
            index: 1,
            value: 2.0,
        };
        let load = |request: &TableRequest| {
            let scale = if request.extname == "OTHER" {
                10.0
            } else {
                1.0
            };
            Ok::<_, Error>(TableData::new([scale, 2.0 * scale, 2.4 * scale], [3]))
        };
        let value = |wcs: &Wcs| wcs.pixel_to_world(&[1.0], PixelOrigin::OneBased).unwrap();
        let names = [parameter(0, "OTHER"), parameter(1, "COLUMN")];

        let wcs = one_table().into_wcs_with_tables(load).unwrap();
        assert_eq!(value(&wcs).values(), [2.0]);
        // The same parameters keep the arrays.
        let mut params = wcs.into_params();
        params.set_ps(&params.ps()).unwrap();
        params.set_pv(&params.pv()).unwrap();
        let wcs = params.into_wcs().unwrap();
        assert_eq!(value(&wcs).values(), [2.0]);

        for change in [0, 1] {
            let mut params = wcs.to_params().unwrap();
            match change {
                0 => params.set_ps(&names).unwrap(),
                _ => params.set_pv(&[version]).unwrap(),
            }
            assert!(matches!(
                params.clone().into_wcs(),
                Err(Error::MissingTables { .. })
            ));
            let again = params.into_wcs_with_tables(load).unwrap();
            let expected = if change == 0 { 20.0 } else { 2.0 };
            assert_eq!(value(&again).values(), [expected]);
        }

        let mut params = one_table();
        params.set_ps(&names).unwrap();
        params.set_pv(&[version]).unwrap();
        params.find_tables().unwrap();
        let request = &params.table_requests()[0];
        assert_eq!((&*request.extname, request.extver), ("OTHER", 2));
        assert_eq!(
            value(&params.into_wcs_with_tables(load).unwrap()).values(),
            [20.0]
        );
    }

    /// A second `-TAB` axis, added to a WCS that has the table of the first.
    #[test]
    fn an_added_axis_gets_its_table() {
        let text = "CTYPE1  = 'LIN--TAB'\nCRVAL1  = 1.0\nPS1_0   = 'T'\nPS1_1   = 'C'\n\
                    CRVAL2  = 1.0\nPS2_0   = 'T'\nPS2_1   = 'D'";
        let mut params = WcsParams::from_header_cards(&cards(text)).unwrap();
        let load = |request: &TableRequest| {
            let scale = if request.column == "D" { 10.0 } else { 1.0 };
            Ok(TableData::new([scale, 2.0 * scale, 4.0 * scale], [3]))
        };
        params.load_tables(load).unwrap();
        params.set_ctype(&["LIN--TAB", "LIN--TAB"]).unwrap();
        let error = params.clone().into_wcs().unwrap_err();
        assert!(error.to_string().contains("load_tables"), "{error}");
        params.load_tables(load).unwrap();
        let wcs = params.into_wcs().unwrap();
        let world = wcs.pixel_to_world_one([1.0, 1.0], PixelOrigin::OneBased);
        assert_eq!(world, Ok([2.0, 20.0]));
    }

    #[test]
    fn a_table_that_cannot_be_loaded_keeps_the_reason() {
        let error = one_table()
            .load_tables(|_| Err("no such extension".into()))
            .unwrap_err();
        assert!(
            matches!(&error, Error::TableNotLoaded { table, .. } if table.contains("column C"))
        );
        assert!(error.to_string().ends_with("no such extension"), "{error}");
        // An error of this crate stays what it is.
        let error = one_table().load_tables(|_| Err(Error::EmptyHeader.into()));
        assert_eq!(error, Err(Error::EmptyHeader));
    }

    #[test]
    fn missing_table_coordinates_match_only_missing_values() -> Result<(), Error> {
        let load = |middle| {
            one_table()
                .into_wcs_with_tables(|_| Ok::<_, Error>(TableData::new([1.0, middle, 3.0], [3])))
        };
        let missing = load(f64::NAN)?;
        let copy = load(f64::NAN)?;
        let complete = load(2.0)?;
        let options = wcslib::compare::CompareOptions::new();
        assert!(!missing.compare(&complete, options, 1e-6)?);
        assert!(!complete.compare(&missing, options, 1e-6)?);
        assert!(!missing.compare(&copy, options, 0.0)?);
        assert!(missing.compare(&copy, options, 1e-6)?);
        let table = &missing.to_tables()?[0];
        assert!(table.approx_eq(&copy.to_tables()?[0], 0.0));
        assert!(!table.approx_eq(&complete.to_tables()?[0], 1e-6));
        Ok(())
    }

    #[test]
    fn a_table_with_nan_flags_the_same_rows_as_the_wcs() {
        let wcs = one_table()
            .into_wcs_with_tables(|_| Ok::<_, Error>(TableData::new([1.0, f64::NAN, 2.4], [3])))
            .unwrap();
        let world = wcs
            .pixel_to_world(&[0.0, 1.0, 2.0], PixelOrigin::OneBased)
            .unwrap();
        assert_eq!(common::bits(world.status()), [0, 1, 0]);
        let table = &wcs.to_tables().unwrap()[0];
        let world = table.intermediate_to_world(&[0.0, 1.0, 2.0]).unwrap();
        assert_eq!(common::bits(world.status()), [0, 1, 0]);
    }

    #[test]
    fn eleven_tables_are_refused() {
        for (count, accepted) in [(10, true), (11, false)] {
            let mut params = WcsParams::new(count).unwrap();
            params.set_ctype(&vec!["WAVE-TAB"; count]).unwrap();
            params.set_crval(&vec![1.0; count]).unwrap();
            params.set_crpix(&vec![1.0; count]).unwrap();
            let names: Vec<PsCard> = (1..=count)
                .flat_map(|axis| {
                    [(0, format!("T{axis}")), (1, "C".to_owned())].map(|(index, value)| PsCard {
                        fits_axis: axis,
                        index,
                        value,
                    })
                })
                .collect();
            params.set_ps(&names).unwrap();
            let result = params
                .into_wcs_with_tables(|_| Ok::<_, Error>(TableData::new([4.0, 5.0, 7.0], [3])));
            match result {
                Ok(wcs) => {
                    assert!(accepted);
                    let world = wcs
                        .pixel_to_world(&vec![2.0; count], PixelOrigin::OneBased)
                        .unwrap();
                    assert_eq!(world.values(), vec![5.0; count]);
                }
                Err(error) => {
                    assert!(!accepted);
                    assert_eq!(error, Error::Unsupported(Unsupported::TooManyTables));
                }
            }
        }
    }

    #[test]
    fn fixers_name_the_missing_tables() {
        let text = "CTYPE1  = 'RA---TAN'\nCTYPE2  = 'DEC--TAN'\nCTYPE3  = 'WAVE-TAB'\n\
                    CRVAL3  = 1.0\nPS3_0   = 'T'\nPS3_1   = 'C'";
        let mut params = WcsParams::from_header_cards(&cards(text)).unwrap();
        let report = params.fix(&FixOptions::new()).unwrap();
        let errors: Vec<_> = report.errors().collect();
        assert!(
            matches!(errors[..], [(Fixer::Celestial, Error::MissingTables { requests })]
                if requests[0].column == "C"),
            "{report}"
        );
    }

    /// Deterministic random numbers below `limit`.
    struct Random(u64);

    impl Random {
        fn below(&mut self, limit: usize) -> usize {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            // In 64 bits, so that a 32-bit target gets the same numbers.
            ((self.0 >> 16) % limit as u64) as usize
        }
    }

    fn perturb(cards: &mut Vec<[u8; 80]>, random: &mut Random) {
        const CARDS: [&str; 6] = [
            "PROJP1  = 3",
            "PV1_3   = 3",
            "PV2_3A  = 0",
            "CTYPE2  = 'TIME-TAB'",
            "PS1_1   = ' '",
            "WCSAXES = 1",
        ];
        let index = random.below(cards.len());
        let other = random.below(cards.len());
        match random.below(7) {
            0 => drop(cards.remove(index)),
            1 => cards.insert(other, cards[index]),
            2 => cards.swap(index, other),
            3 => cards.insert(index, super::cards(CARDS[random.below(CARDS.len())])[0]),
            4 => {
                // Change a digit of the keyword or the value.
                let digits: Vec<usize> = (0..30)
                    .filter(|&i| cards[index][i].is_ascii_digit())
                    .collect();
                if !digits.is_empty() {
                    cards[index][digits[random.below(digits.len())]] =
                        b'0' + random.below(10) as u8;
                }
            }
            5 => cards[index][random.below(30)] = b" A'-.129/=ET"[random.below(12)],
            _ => cards[index][5 + random.below(3)] = b" AB"[random.below(3)],
        }
    }

    /// The kind of an error, with the function of WCSLIB that failed.
    fn variant(error: Error) -> String {
        match error {
            Error::Library(error) => format!("{} {:?}", error.function, error.kind),
            Error::Unsupported(feature) => format!("{feature:?}"),
            error => {
                let text = format!("{error:?}");
                let end = text.find(|c: char| !c.is_alphanumeric());
                text[..end.unwrap_or(text.len())].to_owned()
            }
        }
    }

    // A header that WCSLIB accepts gives a WCS that can be filled, copied and
    // used. Any other one gives an error.
    #[test]
    fn perturbed_headers_are_handled() {
        let mut random = Random(2027);
        let mut usable = 0;
        let mut errors = BTreeSet::new();
        let bases = [
            cards(TWO_TABLES),
            keyrec_cards("wcstab.keyrec")
                .into_iter()
                .filter(|card| !card.starts_with(b"COMMENT") && !card.starts_with(b"END"))
                .collect(),
        ];
        for round in 0..2000 {
            let mut cards = bases[round % 2].clone();
            for _ in 0..=random.below(4) {
                perturb(&mut cards, &mut random);
            }
            errors.extend(CelestialWcs::from_header_cards(&cards).err().map(variant));
            errors.extend(Wcs::from_header_bytes(&cards.concat()).err().map(variant));
            let key = [' ', 'A'][random.below(2)];
            let params = WcsHeader::parse_cards(&cards, &ParseOptions::default())
                .and_then(|header| header.params(key));
            let params = match params {
                Ok(params) => params,
                Err(error) => {
                    errors.insert(variant(error));
                    continue;
                }
            };
            let mut length = 0;
            let wcs = params.clone().into_wcs_with_tables(|request| {
                let shape = match request.kind {
                    TableArray::Index => vec![length],
                    TableArray::Coordinates => {
                        length = 1 + random.below(4);
                        let mut shape = vec![length; request.dimensions];
                        shape[0] = request.dimensions - 1;
                        shape
                    }
                };
                let count = shape.iter().product();
                Ok::<_, Error>(TableData::new(
                    (0..count)
                        .map(|k| (k / shape[0].min(2)) as f64)
                        .collect::<Vec<f64>>(),
                    shape,
                ))
            });
            let wcs = match wcs {
                Ok(wcs) => wcs,
                Err(error) => {
                    errors.insert(variant(error));
                    continue;
                }
            };
            usable += 1;
            let naxis = wcs.naxis();
            let wcs = wcs.clone();
            for value in [-1.0, 0.3, 0.9, 1.5, 2.0, 4.4, 1e300, f64::NAN] {
                let pixel = vec![value; naxis];
                if let Ok(world) = wcs.pixel_to_world(&pixel, PixelOrigin::OneBased) {
                    let _ = wcs.world_to_pixel(world.values(), PixelOrigin::OneBased);
                }
                let _ = wcs.world_to_pixel(&pixel, PixelOrigin::OneBased);
            }
        }
        assert!(usable > 300, "{usable} usable headers");
        // A change of the changes above must not lose a kind of failure.
        let expected = [
            "InvalidArgument",
            "MissingTables",
            "NoAlternateWcs",
            "NotTwoAxes",
            "RejectedWcsCards",
            "TooManyAxes",
            "wcspih InvalidTable",
            "wcsset InconsistentAxisTypes",
        ];
        assert_eq!(errors, expected.map(str::to_owned).into());
    }
}
