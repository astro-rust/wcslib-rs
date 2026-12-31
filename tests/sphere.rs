//! Rotations against WCSLIB's `tsph.c`, distances against known geometry.

use wcslib_rust::sphere::{EulerAngles, distance_and_position_angle, offset_by};

/// Tolerance of `tsph.c` in degrees of arc.
const TOLERANCE: f64 = 1.0e-12;

fn assert_closed(expected: &[[f64; 2]], actual: &[[f64; 2]]) {
    for (expected, actual) in expected.iter().zip(actual) {
        let mut longitude = (expected[0] - actual[0]).abs();
        if longitude > 180.0 {
            longitude = (longitude - 360.0).abs();
        }
        longitude *= expected[1].to_radians().cos();
        let latitude = (expected[1] - actual[1]).abs();
        assert!(
            longitude <= TOLERANCE && latitude <= TOLERANCE,
            "{expected:?} {actual:?}"
        );
    }
}

/// Port of `tsph.c`: identity, antipodal and general rotation on the one
/// degree grid with two round trips, then points close to the poles.
#[test]
fn rotations_close() {
    let grid: Vec<[f64; 2]> = (-90..=90)
        .rev()
        .flat_map(|lat| (-180..=180).map(move |lng| [f64::from(lng), f64::from(lat)]))
        .collect();
    for colatitude in [0.0, 180.0, 30.0] {
        let euler = EulerAngles::new(90.0, colatitude, -90.0).unwrap();
        let native = euler.celestial_to_native(&grid);
        // Exact results are expected for the special cases.
        if colatitude == 0.0 {
            assert_eq!(native, grid);
        } else if colatitude == 180.0 {
            assert!(
                native
                    .iter()
                    .zip(&grid)
                    .all(|(native, grid)| *native == [-grid[0], -grid[1]])
            );
        }
        let once = euler.native_to_celestial(&native);
        let mut twice = once.clone();
        euler.celestial_to_native_in_place(&mut twice);
        euler.native_to_celestial_in_place(&mut twice);
        assert_closed(&grid, &once);
        assert_closed(&grid, &twice);
    }

    let euler = EulerAngles::new(90.0, 30.0, -90.0).unwrap();
    let polar: Vec<[f64; 2]> = [-1.0, 1.0]
        .into_iter()
        .flat_map(|sign| {
            (0..12).map(move |i| {
                let zeta = 0.1_f64.powi(i);
                [-180.0 + 30.0 * f64::from(i), sign * (90.0 - zeta)]
            })
        })
        .collect();
    assert_closed(
        &polar,
        &euler.native_to_celestial(&euler.celestial_to_native(&polar)),
    );
}

/// The cases a user of `tsphdpa.c` can check by hand.
#[test]
fn distances_and_position_angles() {
    let cases = [
        // reference, point, distance, position angle
        ([0.0, 0.0], [0.0, 10.0], 10.0, 0.0),
        ([0.0, 0.0], [10.0, 0.0], 10.0, 90.0),
        ([0.0, 0.0], [350.0, 0.0], 10.0, -90.0),
        ([120.0, 30.0], [300.0, 30.0], 120.0, 0.0),
        ([40.0, 0.0], [130.0, 45.0], 90.0, 45.0),
        // At the pole the angle counts from the meridian opposite to lng0.
        ([0.0, 90.0], [60.0, 80.0], 10.0, 120.0),
    ];
    for (reference, point, distance, angle) in cases {
        let row = distance_and_position_angle(reference, &[point])[0];
        assert!(
            (row[0] - distance).abs() < TOLERANCE,
            "{reference:?} {row:?}"
        );
        assert!((row[1] - angle).abs() < TOLERANCE, "{reference:?} {row:?}");
    }
}

/// Against the haversine formula, and back with the inverse function.
#[test]
fn distances_match_the_haversine_formula() {
    let reference = [201.0, -43.0];
    let points: Vec<[f64; 2]> = (0..500)
        .map(|i| {
            let i = f64::from(i);
            [(i * 47.0) % 360.0, (i * 31.0) % 170.0 - 85.0]
        })
        .collect();
    let rows = distance_and_position_angle(reference, &points);
    for (point, row) in points.iter().zip(&rows) {
        let [lng, lat] = point.map(f64::to_radians);
        let [lng0, lat0] = reference.map(f64::to_radians);
        let h = ((lat - lat0) / 2.0).sin().powi(2)
            + lat.cos() * lat0.cos() * ((lng - lng0) / 2.0).sin().powi(2);
        let distance = 2.0 * h.sqrt().asin();
        let angle = (lat.cos() * (lng - lng0).sin())
            .atan2(lat0.cos() * lat.sin() - lat0.sin() * lat.cos() * (lng - lng0).cos());
        assert!((row[0] - distance.to_degrees()).abs() < 1e-10, "{point:?}");
        let turn = (row[1] - angle.to_degrees()).rem_euclid(360.0);
        assert!(turn.min(360.0 - turn) < 1e-10, "{point:?}");
    }
    assert_closed(&points, &offset_by(reference, &rows));
}

#[test]
fn non_finite_values_give_nan() {
    let points = [[f64::NAN, 10.0], [20.0, 10.0]];
    let rows = distance_and_position_angle([0.0, 0.0], &points);
    assert!(rows[0].iter().all(|value| value.is_nan()));
    assert!(rows[1].iter().all(|value| value.is_finite()));
    let native = EulerAngles::new(0.0, 0.0, 180.0)
        .unwrap()
        .celestial_to_native(&points);
    assert!(native[0].iter().all(|value| value.is_nan()));
    assert_eq!(native[1], [20.0, 10.0]);
    assert!(offset_by([f64::INFINITY, 0.0], &points)[1][0].is_nan());
    assert!(EulerAngles::new(f64::NAN, 0.0, 0.0).is_err());
}
