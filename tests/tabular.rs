//! `tab.h` against WCSLIB's own test and analytic values.

use wcslib_rust::Error;
use wcslib_rust::tabular::{TableAxis, Tabular};

/// Closure tolerance of WCSLIB's `ttab1.c`.
const TOLERANCE: f64 = 1e-8;

fn assert_closes(table: &Tabular, x: &[f64]) -> Vec<f64> {
    let world = table.intermediate_to_world(x).unwrap();
    let back = table.world_to_intermediate(&world.coords).unwrap();
    assert!(world.status.iter().chain(&back.status).all(|&s| s == 0));
    for (x, back) in x.iter().zip(&back.coords) {
        assert!((x - back).abs() <= TOLERANCE, "{x} became {back}");
    }
    world.coords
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
    assert_eq!(world.status, [1, 1, 0]);
    assert!(world.coords[0].is_nan() && world.coords[1].is_nan());
    let x = table
        .world_to_intermediate(&[0.0, 200.0, f64::NAN])
        .unwrap();
    assert_eq!(x.status, [1, 1, 1]);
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
    for (x, world) in x.iter().zip(&world.coords) {
        let bin = 2 * *x as usize;
        let expected = TIME_COORDS[bin] + x.fract() * (TIME_COORDS[bin + 1] - TIME_COORDS[bin]);
        assert!((world - expected).abs() < 1e-9);
    }
    #[cfg(wcslib_fixes)]
    assert_closes(&table, &x);
    #[cfg(not(wcslib_fixes))]
    assert!(matches!(
        table.world_to_intermediate(&world.coords),
        Err(Error::InvalidArgument(_))
    ));
}

#[cfg(wcslib_fixes)]
#[test]
fn indexed_tables_extrapolate_and_handle_constant_intervals() {
    for index in [[1.0, 2.0, 3.0], [-4.0, -5.0, -6.0]] {
        let table = Tabular::new(&[TableAxis::with_index(index)], &[5.0, 6.0, 8.0]).unwrap();
        let step = index[1] - index[0];
        assert_closes(&table, &[index[0] - 0.3 * step, index[2] + 0.3 * step]);
    }
    let bins = [TableAxis::with_index([1.0, 2.0, 2.0, 3.0])];
    let table = Tabular::new(&bins, &[5.0, 6.0, 7.0, 7.0]).unwrap();
    let x = table.world_to_intermediate(&[7.0]).unwrap();
    assert_eq!((x.coords, x.status), (vec![2.0], vec![0]));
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
    assert_eq!(world.status, [3; 4]);
    let outside = [-1.0, 0.0, 0.0, -2.0, 4.0, 0.0, 0.0, 1.0];
    let x = table.world_to_intermediate(&outside).unwrap();
    assert_eq!(x.status, [3; 4]);
    let x = table.world_to_intermediate(&[f64::NAN, 0.0]).unwrap();
    assert_eq!(x.status, [1]);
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
    assert_eq!(copy.coords()[..7], coords[..7]);
    drop(table);

    let mut shifted = coords;
    shifted[2] = 1.01;
    let shifted = Tabular::new(&axes, &shifted).unwrap();
    assert!(shifted.approx_eq(&copy, 0.011) && !shifted.approx_eq(&copy, 0.009));
    assert!(copy.to_text().contains("K: "));

    // Moves in x at element 1 change world element 0 along the first axis.
    let world = copy.intermediate_to_world(&[1.0, 0.5]).unwrap();
    assert_eq!((world.coords, world.status), (vec![0.0, 0.5], vec![0]));
}

#[test]
fn invalid_tables_are_refused() {
    let refused = |axes: &[TableAxis], coords: &[f64]| {
        matches!(Tabular::new(axes, coords), Err(Error::InvalidArgument(_)))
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
    let same = [TableAxis::new(1).element(0), TableAxis::new(1).element(0)];
    assert!(refused(&same, &[1.0, 2.0]));
}
