//! Logarithmic axes, with the closure test of WCSLIB's `tlog.c`.

mod common;

use wcslib_rust::Error;
use wcslib_rust::error::CoordinateError;
use wcslib_rust::error::ErrorKind;
use wcslib_rust::logarithmic::{intermediate_to_world, world_to_intermediate};

#[test]
fn closure_of_a_logarithmic_axis() {
    let (crval, count, tolerance) = (3.3, 10_000, 2.0e-13);
    let step = 40.0 / f64::from(count) / 2.0;
    let x: Vec<f64> = (0..count)
        .map(|j| f64::from(2 * j - count) * step)
        .collect();

    let world = intermediate_to_world(crval, &x).unwrap();
    assert!(world.all_valid());
    for (&x, &world) in x.iter().zip(world.values()) {
        let expected = crval * (x / crval).exp();
        assert!((world / expected - 1.0).abs() < 1e-14);
    }

    let closure = world_to_intermediate(crval, world.values()).unwrap();
    assert!(closure.all_valid());
    for (&x, &closure) in x.iter().zip(closure.values()) {
        let scale = if x == 0.0 { 1.0 } else { x };
        assert!(((closure - x) / scale).abs() <= tolerance, "{x} {closure}");
    }
}

#[test]
fn invalid_elements_and_reference_values() {
    let x = world_to_intermediate(1.0, &[1.0, -1.0, 0.0, f64::INFINITY, 1.0]).unwrap();
    assert_eq!(common::bits(x.status()), [0, 1, 1, 1, 0]);
    assert_eq!(x.values()[4], 0.0);
    assert!(x.values()[1..4].iter().all(|value| value.is_nan()));

    // An invalid element far into a long batch
    let mut long = vec![1.0; 3000];
    long[2500] = -1.0;
    let x = world_to_intermediate(1.0, &long).unwrap();
    assert_eq!(
        (
            common::bits(x.status()).iter().sum::<u32>(),
            x.status()[2500].bits()
        ),
        (1, 1)
    );
    assert!(x.values()[2500].is_nan());

    let world = intermediate_to_world(1.0, &[f64::NEG_INFINITY, 0.0]).unwrap();
    assert_eq!(common::bits(world.status()), [1, 0]);

    assert!(intermediate_to_world(0.0, &[]).is_err());
    assert!(intermediate_to_world(f64::NAN, &[1.0]).is_err());
    let Err(Error::Library(error)) = intermediate_to_world(0.0, &[1.0]) else {
        panic!("a reference value of zero is invalid");
    };
    assert_eq!(error.function, "logx2s");
    assert_eq!(error.kind, ErrorKind::InvalidParameter);
    assert_eq!(error.status, 2);
    assert_eq!(error.message, "Invalid log-coordinate reference value");
}

#[test]
fn an_overflow_is_a_result_that_is_not_finite() {
    let world = intermediate_to_world(1.0, &[1.0, 1e4, f64::NAN]).unwrap();
    assert_eq!(world.get(1), Some(Err(CoordinateError::NonFiniteOutput)));
    assert_eq!(world.get(2), Some(Err(CoordinateError::NonFiniteInput)));
    assert!(world.values()[1].is_nan());
}
