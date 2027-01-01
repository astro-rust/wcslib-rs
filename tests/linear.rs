//! The linear transformation alone. Ported from WCSLIB's `C/test/tlin.c`.

mod common;

use wcslib_rust::distortion::Domain;
use wcslib_rust::distortion::{
    AxisDistortion, Distortion, DistortionKind, DistortionParams, Stage,
};
use wcslib_rust::error::CoordinateError;
use wcslib_rust::error::{ErrorKind, LibraryError};
use wcslib_rust::linear::Linear;
use wcslib_rust::{Error, PixelOrigin};

const FITS: PixelOrigin = PixelOrigin::OneBased;
/// `tol` in `tlin.c`, in pixels.
const CLOSURE: f64 = 1e-13;

fn tlin() -> Linear {
    let mut pc = [0.0; 25];
    for axis in 0..5 {
        pc[axis * 6] = 1.0;
    }
    pc[1] = 0.5;
    pc[5] = 0.5;
    Linear::new(
        &[256.0, 256.0, 64.0, 128.0, 1.0],
        &pc,
        &[1.2, 2.3, 3.4, 4.5, 5.6],
    )
    .unwrap()
}

#[test]
fn five_axes_match_the_matrix_and_close() {
    let linear = tlin();
    let pixels = [
        303.0, 265.0, 112.4, 144.5, 28.2, //
        19.0, 57.0, 2.0, 15.0, 42.0,
    ];
    let world = linear.pixel_to_intermediate(&pixels, FITS).unwrap();
    assert_eq!(common::bits(world.status()), [0, 0]);
    for (pixel, world) in pixels.chunks(5).zip(world.values().chunks(5)) {
        let offset: Vec<f64> = pixel
            .iter()
            .zip(linear.crpix())
            .map(|(p, r)| p - r)
            .collect();
        for (axis, world) in world.iter().enumerate() {
            let row = &linear.pc()[axis * 5..][..5];
            let sum: f64 = row
                .iter()
                .zip(&offset)
                .map(|(pc, offset)| pc * offset)
                .sum();
            assert!((world - linear.cdelt()[axis] * sum).abs() < 1e-12);
        }
    }
    let closure = linear.intermediate_to_pixel(world.values(), FITS).unwrap();
    for (pixel, closed) in pixels.iter().zip(closure.values()) {
        assert!((pixel - closed).abs() <= CLOSURE, "{pixel} {closed}");
    }

    // The same transformation in zero-based pixels, for more than one chunk.
    let zero_based: Vec<f64> = pixels.iter().map(|value| value - 1.0).collect();
    let many = zero_based.repeat(300);
    let origin = PixelOrigin::ZeroBased;
    let copy = linear.clone();
    let again = std::thread::spawn(move || copy.pixel_to_intermediate(&many, origin))
        .join()
        .unwrap()
        .unwrap();
    for row in again.values().chunks(10) {
        for (actual, expected) in row.iter().zip(world.values()) {
            assert!((actual - expected).abs() < 1e-12);
        }
    }
}

#[test]
fn non_finite_rows_are_flagged_alone() {
    let linear = Linear::new(&[1.0, 1.0], &[1.0, 0.0, 0.0, 1.0], &[2.0, 3.0]).unwrap();
    let world = linear
        .pixel_to_intermediate(&[2.0, 2.0, f64::NAN, 2.0, 2.0, f64::INFINITY], FITS)
        .unwrap();
    assert_eq!(common::bits(world.status()), [0, 1, 2]);
    assert_eq!(world.values()[..2], [2.0, 3.0]);
    assert!(world.values()[2..].iter().all(|value| value.is_nan()));

    let statistics = linear
        .distortion_statistics(&[Domain::new(1.0, 9.0); 2], FITS)
        .unwrap();
    assert!(linear.is_affine());
    assert!(linear.describe().unwrap().contains("cdelt"));
    assert_eq!((statistics.samples, statistics.total.max), (0, 0.0));
}

#[test]
fn invalid_parameters_are_errors() {
    for matrix in [
        [1.0, 2.0, 0.0, 0.0],
        [1.0, 2.0, 2.0, 4.0],
        [0.1, 0.2, 0.3, 0.6],
    ] {
        let result = Linear::new(&[0.0, 0.0], &matrix, &[1.0, 1.0]);
        assert!(
            matches!(
                result,
                Err(Error::Library(LibraryError {
                    kind: ErrorKind::SingularMatrix,
                    ..
                }))
            ),
            "{result:?}"
        );
    }
    assert!(matches!(
        Linear::new(&[0.0, 0.0], &[1.0, 0.0], &[1.0, 1.0]),
        Err(Error::InvalidArgument { .. })
    ));
    assert!(matches!(
        Linear::new(&[0.0, f64::NAN], &[1.0, 0.0, 0.0, 1.0], &[1.0, 1.0]),
        Err(Error::InvalidArgument { .. })
    ));
    let mut params = DistortionParams::new(Stage::Prior, 1);
    params.axes[0] = Some(AxisDistortion::new(DistortionKind::Tpd).with("NAXES", 1));
    assert!(matches!(
        tlin().with_distortion(Distortion::new(&params).unwrap()),
        Err(Error::InvalidArgument { .. })
    ));
    let too_many = Linear::new(&[0.0; 40], &[0.0; 1600], &[1.0; 40]);
    assert!(matches!(too_many, Err(Error::Library(_))), "{too_many:?}");
    assert!(matches!(
        tlin().pixel_to_intermediate(&[1.0; 7], FITS),
        Err(Error::InvalidArgument { .. })
    ));
}

/// An overflow has the same error as in every other transform.
#[test]
fn an_overflow_is_a_result_that_is_not_finite() {
    let error = Some(Err(CoordinateError::NonFiniteOutput));
    let linear = Linear::new(&[0.0; 2], &[1.0, 0.0, 0.0, 1.0], &[1e300, 1.0]).unwrap();
    let world = linear.pixel_to_intermediate(&[1e10, 1.0], FITS).unwrap();
    assert_eq!(world.get(0), error);
    assert!(world.status()[0].axes().eq([0, 1]));
    assert!(world.values().iter().all(|value| value.is_nan()));
    let mut params = DistortionParams::new(Stage::Prior, 1);
    params.axes[0] = Some(
        AxisDistortion::new(DistortionKind::Tpd)
            .with("NAXES", 1)
            .with("TPD.FWD.1", 1e300),
    );
    let distortion = Distortion::new(&params).unwrap();
    assert_eq!(distortion.distort(&[1e10]).unwrap().get(0), error);
}
