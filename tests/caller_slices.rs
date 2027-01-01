//! The functions that write into slices of the caller. They give the same as
//! the ones that return a new result, which the other tests compare with
//! references.

mod common;

use std::fmt::Debug;

use wcslib_rust::celestial::Celestial;
use wcslib_rust::distortion::{
    AxisDistortion, Distortion, DistortionKind, DistortionParams, Stage,
};
use wcslib_rust::linear::Linear;
use wcslib_rust::projection::{Projection, ProjectionCode};
use wcslib_rust::spectral::{RestValue, Spectral, SpectralVariable, convert, convert_into};
use wcslib_rust::tabular::{TableAxis, Tabular};
use wcslib_rust::{
    CelestialWcs, Error, PixelOrigin, Status, Wcs, coordinates::CoordinateStepsMut, logarithmic,
};

const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

/// Compare the output of `write` with these values, which have a valid and an
/// invalid row, and check that it refuses slices of another length.
#[track_caller]
fn check<T: Copy + Debug + Default>(
    values: &[T],
    status: &[Status],
    write: impl Fn(&mut [T], &mut [Status]) -> Result<(), Error>,
) {
    assert_eq!(common::invalid(status), [0, 1]);
    let mut output = vec![T::default(); values.len()];
    let mut flags = vec![Status::VALID; status.len()];
    write(&mut output, &mut flags).unwrap();
    // The text of a number is exact, and NaN equals NaN.
    assert_eq!(format!("{output:?}"), format!("{values:?}"));
    assert_eq!(flags, status);
    for result in [
        write(&mut output[1..], &mut flags),
        write(&mut output, &mut flags[1..]),
    ] {
        assert!(matches!(
            result,
            Err(Error::InvalidArgument { what: "output", .. })
        ));
    }
}

#[test]
fn images_and_cubes() {
    let wcs = Wcs::builder(2)
        .ctype(["DEC--TAN", "RA---TAN"])
        .crval([22.0, 83.0])
        .cdelt([0.1, -0.1])
        .build()
        .unwrap();
    let pixels = [3.0, 4.0, f64::NAN, 1.0];
    // The second position is on the other side of the sky.
    let world = [22.5, 84.0, -22.0, 263.0];

    let result = wcs.pixel_to_world(&pixels, ZERO).unwrap();
    check(result.values(), result.status(), |output, status| {
        wcs.pixel_to_world_into(&pixels, ZERO, output, status)
    });
    let result = wcs.world_to_pixel(&world, ZERO).unwrap();
    check(result.values(), result.status(), |output, status| {
        wcs.world_to_pixel_into(&world, ZERO, output, status)
    });

    let sky = CelestialWcs::try_from(wcs).unwrap();
    let (pixels, world) = (
        [[3.0, 4.0], [f64::NAN, 1.0]],
        [[84.0, 22.5], [263.0, -22.0]],
    );
    let result = sky.pixel_to_world(&pixels, ZERO).unwrap();
    check(result.values(), result.status(), |output, status| {
        sky.pixel_to_world_into(&pixels, ZERO, output, status)
    });
    let result = sky.world_to_pixel(&world, ZERO).unwrap();
    check(result.values(), result.status(), |output, status| {
        sky.world_to_pixel_into(&world, ZERO, output, status)
    });
}

#[test]
fn intermediate_steps() {
    let wcs = Wcs::builder(3)
        .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
        .crval([83.0, 22.0, 1e9])
        .cdelt([-0.1, 0.1, 1e6])
        .build()
        .unwrap();
    let pixels = [3.0, 4.0, 5.0, f64::NAN, 1.0, 1.0];
    let world = [84.0, 22.5, 1.1e9, 263.0, -22.0, 1e9];
    for inverse in [false, true] {
        let steps = if inverse {
            wcs.world_to_pixel_steps(&world, ZERO)
        } else {
            wcs.pixel_to_world_steps(&pixels, ZERO)
        };
        let steps = steps.unwrap();
        // `lengths` are those of the values, the intermediate and the native
        // coordinates and the status.
        let write = |lengths: [usize; 4]| {
            let [mut values, mut intermediate] = [lengths[0], lengths[1]].map(|n| vec![0.0; n]);
            let mut native = vec![[0.0; 2]; lengths[2]];
            let mut status = vec![Status::VALID; lengths[3]];
            let output = CoordinateStepsMut {
                values: &mut values,
                intermediate: &mut intermediate,
                native: &mut native,
                status: &mut status,
            };
            if inverse {
                wcs.world_to_pixel_steps_into(&world, ZERO, output)?;
            } else {
                wcs.pixel_to_world_steps_into(&pixels, ZERO, output)?;
            }
            Ok::<_, Error>(format!("{values:?} {intermediate:?} {native:?} {status:?}"))
        };
        let expected = format!(
            "{:?} {:?} {:?} {:?}",
            steps.values(),
            steps.intermediate(),
            steps.native(),
            steps.status()
        );
        assert_eq!(common::invalid(steps.status()), [0, 1]);
        assert_eq!(write([6, 6, 2, 2]), Ok(expected));
        for lengths in [[5, 6, 2, 2], [6, 5, 2, 2], [6, 6, 1, 2], [6, 6, 2, 1]] {
            assert!(matches!(write(lengths), Err(Error::InvalidArgument { .. })));
        }
    }
}

#[test]
fn celestial_steps() {
    let points = [[10.0, 60.0], [0.0, -60.0]];
    let tan = Projection::new(ProjectionCode::Tan).unwrap();
    let result = tan.native_to_plane(&points).unwrap();
    check(result.values(), result.status(), |output, status| {
        tan.native_to_plane_into(&points, output, status)
    });
    let plane = [[10.0, 20.0], [0.0, -60.0]];
    let sin = Projection::new(ProjectionCode::Sin).unwrap();
    let result = sin.plane_to_native(&plane).unwrap();
    check(result.values(), result.status(), |output, status| {
        sin.plane_to_native_into(&plane, output, status)
    });

    // Here, the native coordinates are an output too.
    let tan = Celestial::new(ProjectionCode::Tan, [0.0, 90.0]).unwrap();
    let result = tan.sky_to_plane(&points).unwrap();
    check(result.values(), result.status(), |output, status| {
        tan.sky_to_plane_into(&points, output, &mut [[0.0; 2]; 2], status)
    });
    check(result.native(), result.status(), |native, status| {
        tan.sky_to_plane_into(&points, &mut [[0.0; 2]; 2], native, status)
    });
    let sin = Celestial::new(ProjectionCode::Sin, [0.0, 90.0]).unwrap();
    let result = sin.plane_to_sky(&plane).unwrap();
    check(result.values(), result.status(), |output, status| {
        sin.plane_to_sky_into(&plane, output, &mut [[0.0; 2]; 2], status)
    });
    check(result.native(), result.status(), |native, status| {
        sin.plane_to_sky_into(&plane, &mut [[0.0; 2]; 2], native, status)
    });
}

#[test]
fn linear_steps() {
    let linear = Linear::new(&[5.0, 6.0], &[1.0, 0.5, 0.0, 1.0], &[2.0, 3.0]).unwrap();
    let rows = [1.0, 2.0, f64::NAN, 2.0];
    let result = linear.pixel_to_intermediate(&rows, ZERO).unwrap();
    check(result.values(), result.status(), |output, status| {
        linear.pixel_to_intermediate_into(&rows, ZERO, output, status)
    });
    let result = linear.intermediate_to_pixel(&rows, ZERO).unwrap();
    check(result.values(), result.status(), |output, status| {
        linear.intermediate_to_pixel_into(&rows, ZERO, output, status)
    });

    let mut params = DistortionParams::new(Stage::Prior, 2);
    let quadratic = AxisDistortion::new(DistortionKind::Tpd).with("NAXES", 2);
    params.axes[0] = Some(quadratic.with("TPD.FWD.4", 1.0));
    let distortion = Distortion::new(&params).unwrap();
    let result = distortion.distort(&rows).unwrap();
    check(result.values(), result.status(), |output, status| {
        distortion.distort_into(&rows, output, status)
    });
    let result = distortion.undistort(&rows).unwrap();
    check(result.values(), result.status(), |output, status| {
        distortion.undistort_into(&rows, output, status)
    });
}

#[test]
fn other_axes() {
    let table = Tabular::new(&[TableAxis::new(3)], &[1.0, 2.0, 4.0]).unwrap();
    let rows = [2.5, 9.0];
    let result = table.intermediate_to_world(&rows).unwrap();
    check(result.values(), result.status(), |output, status| {
        table.intermediate_to_world_into(&rows, output, status)
    });
    let result = table.world_to_intermediate(&rows).unwrap();
    check(result.values(), result.status(), |output, status| {
        table.world_to_intermediate_into(&rows, output, status)
    });

    let rows = [1.5, f64::NAN];
    let result = logarithmic::intermediate_to_world(3.0, &rows).unwrap();
    check(result.values(), result.status(), |output, status| {
        logarithmic::intermediate_to_world_into(3.0, &rows, output, status)
    });
    let result = logarithmic::world_to_intermediate(3.0, &rows).unwrap();
    check(result.values(), result.status(), |output, status| {
        logarithmic::world_to_intermediate_into(3.0, &rows, output, status)
    });

    let axis = Spectral::new("WAVE-F2W".parse().unwrap(), 0.2, RestValue::None).unwrap();
    let result = axis.intermediate_to_world(&[0.01, f64::NAN]).unwrap();
    check(result.values(), result.status(), |output, status| {
        axis.intermediate_to_world_into(&[0.01, f64::NAN], output, status)
    });
    let result = axis.world_to_intermediate(&[0.21, 0.0]).unwrap();
    check(result.values(), result.status(), |output, status| {
        axis.world_to_intermediate_into(&[0.21, 0.0], output, status)
    });

    let (from, to) = (
        SpectralVariable::Frequency,
        SpectralVariable::VacuumWavelength,
    );
    let result = convert(from, to, RestValue::None, &[1e9, 0.0]).unwrap();
    check(result.values(), result.status(), |output, status| {
        convert_into(from, to, RestValue::None, &[1e9, 0.0], output, status)
    });
}
