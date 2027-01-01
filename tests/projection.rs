//! Map projections against WCSLIB's `tprj1.c` and against their formulas.

use wcslib_rust::projection::{
    BoundsChecks, Points, Projection, ProjectionBuilder, ProjectionCode,
};
use wcslib_rust::{Error, ErrorKind};

const DEGREE: f64 = 180.0 / std::f64::consts::PI;

/// Projection, latitude limits and tolerance in degrees, as in `tprj1.c`.
type Case = (ProjectionCode, &'static [(usize, f64)], i32, i32, f64);

const TOLERANCE: f64 = 1.0e-9;

#[rustfmt::skip]
const CASES: [Case; 28] = {
    use ProjectionCode::*;
    [
        (Azp, &[(1, 0.5), (2, 30.0)], 90, 5, TOLERANCE),
        (Szp, &[(1, 0.5), (2, 210.0), (3, 60.0)], 90, -25, TOLERANCE),
        (Tan, &[], 90, 5, TOLERANCE),
        (Stg, &[], 90, -85, TOLERANCE),
        (Sin, &[(1, -0.3), (2, 0.5)], 90, 45, TOLERANCE),
        (Arc, &[], 90, -90, TOLERANCE),
        (Zpn, &[(0, 0.0), (1, 0.95), (2, -0.025), (3, -0.15833), (4, 0.00208),
                (5, 0.00792), (6, -0.00007), (7, -0.00019), (8, 0.0), (9, 0.0)],
         90, 10, TOLERANCE),
        (Zea, &[], 90, -85, TOLERANCE),
        (Air, &[(1, 45.0)], 90, -85, TOLERANCE),
        (Cyp, &[(1, 3.0), (2, 0.8)], 90, -90, TOLERANCE),
        (Cea, &[(1, 0.75)], 90, -90, TOLERANCE),
        (Car, &[], 90, -90, TOLERANCE),
        (Mer, &[], 85, -85, TOLERANCE),
        (Sfl, &[], 90, -90, TOLERANCE),
        (Par, &[], 90, -90, TOLERANCE),
        (Mol, &[], 90, -90, TOLERANCE),
        (Ait, &[], 90, -90, TOLERANCE),
        (Cop, &[(1, 60.0), (2, 15.0)], 90, -25, TOLERANCE),
        (Coe, &[(1, 60.0), (2, -15.0)], 90, -90, TOLERANCE),
        (Cod, &[(1, -60.0), (2, 15.0)], 90, -90, TOLERANCE),
        (Coo, &[(1, -60.0), (2, -15.0)], 85, -90, TOLERANCE),
        (Bon, &[(1, 30.0)], 90, -90, TOLERANCE),
        (Pco, &[], 90, -90, TOLERANCE),
        (Tsc, &[], 90, -90, TOLERANCE),
        (Csc, &[], 90, -90, 4.0e-2),
        (Qsc, &[], 90, -90, TOLERANCE),
        (Hpx, &[(1, 4.0), (2, 3.0)], 90, -90, TOLERANCE),
        (Xph, &[], 90, -90, TOLERANCE),
    ]
};

fn builder(case: &Case) -> ProjectionBuilder {
    case.1
        .iter()
        .fold(Projection::builder(case.0), |builder, &(m, value)| {
            builder.parameter(m, value)
        })
}

/// One degree grid between the latitude limits.
fn grid(north: i32, south: i32) -> Vec<[f64; 2]> {
    (south..=north)
        .rev()
        .flat_map(|lat| (-180..=180).map(move |lng| [f64::from(lng), f64::from(lat)]))
        .collect()
}

fn longitude_difference(a: f64, b: f64) -> f64 {
    let difference = (a - b).abs();
    if difference > 180.0 {
        (difference - 360.0).abs()
    } else {
        difference
    }
}

/// An unmodified WCSLIB 8.10 cannot deproject the central meridian of `PCO`.
fn on_unsupported_meridian(code: ProjectionCode, x: f64) -> bool {
    !cfg!(wcslib_fixes) && code == ProjectionCode::Pco && x == 0.0
}

/// Port of `tprj1.c`: closure over the sphere, then near the reference point.
#[test]
fn closure_of_all_projections() {
    for case in &CASES {
        let &(code, _, north, south, tolerance) = case;
        let projection = builder(case).build().unwrap();

        let native = grid(north, south);
        let Points {
            coords: plane,
            status,
        } = projection.native_to_plane(&native).unwrap();
        assert!(status.iter().all(|&status| status == 0), "{code}");
        let Points { coords: back, .. } = projection.plane_to_native(&plane).unwrap();
        for (native, back) in native.iter().zip(&back) {
            if on_unsupported_meridian(code, native[0]) {
                continue;
            }
            let latitude = (native[1] - back[1]).abs();
            assert!(latitude <= tolerance, "{code} {native:?} {back:?}");
            if native[1].abs() != 90.0 {
                let longitude = longitude_difference(native[0], back[0]);
                assert!(longitude <= tolerance, "{code} {native:?} {back:?}");
            }
        }

        let steps: Vec<f64> = (0..12).map(|i| 0.1_f64.powi(i)).collect();
        let axis: Vec<f64> = steps
            .iter()
            .map(|step| -step)
            .chain([0.0])
            .chain(steps.iter().rev().copied())
            .collect();
        let plane: Vec<[f64; 2]> = axis
            .iter()
            .flat_map(|&y| axis.iter().map(move |&x| [x, y]))
            .collect();
        let Points {
            coords: native,
            status: inverse,
        } = projection.plane_to_native(&plane).unwrap();
        let Points {
            coords: back,
            status: forward,
        } = projection.native_to_plane(&native).unwrap();
        for (i, (plane, back)) in plane.iter().zip(&back).enumerate() {
            if on_unsupported_meridian(code, plane[0]) {
                continue;
            }
            assert_eq!((inverse[i], forward[i]), (0, 0), "{code} {plane:?}");
            let distance = (plane[0] - back[0]).hypot(plane[1] - back[1]);
            assert!(distance <= tolerance, "{code} {plane:?} {back:?}");
        }
    }
}

/// Plane coordinates against the formulas of FITS Paper II.
#[test]
fn plane_coordinates_follow_the_formulas() {
    use ProjectionCode::*;
    let native = grid(85, 5);
    let zenithal = |radius: fn(f64) -> f64| {
        move |[phi, theta]: [f64; 2]| {
            let (sin, cos) = phi.to_radians().sin_cos();
            let radius = radius(theta.to_radians()) * DEGREE;
            [radius * sin, -radius * cos]
        }
    };
    let quarter = std::f64::consts::FRAC_PI_2;
    type Formula = Box<dyn Fn([f64; 2]) -> [f64; 2]>;
    let formulas: [(ProjectionCode, Formula); 8] = [
        (Tan, Box::new(zenithal(|t| 1.0 / t.tan()))),
        (Stg, Box::new(zenithal(|t| 2.0 * t.cos() / (1.0 + t.sin())))),
        (Sin, Box::new(zenithal(f64::cos))),
        (
            Arc,
            Box::new(zenithal(move |t| std::f64::consts::FRAC_PI_2 - t)),
        ),
        (Zea, Box::new(zenithal(|t| (2.0 * (1.0 - t.sin())).sqrt()))),
        (Car, Box::new(|native| native)),
        (
            Mer,
            Box::new(move |[phi, theta]| {
                [
                    phi,
                    ((quarter + theta.to_radians()) / 2.0).tan().ln() * DEGREE,
                ]
            }),
        ),
        (
            Sfl,
            Box::new(|[phi, theta]| [phi * theta.to_radians().cos(), theta]),
        ),
    ];
    for (code, formula) in formulas {
        let projection = Projection::new(code).unwrap();
        let Points { coords: plane, .. } = projection.native_to_plane(&native).unwrap();
        for (&native, plane) in native.iter().zip(&plane) {
            let expected = formula(native);
            let distance = (plane[0] - expected[0]).hypot(plane[1] - expected[1]);
            assert!(distance < 1e-9, "{code} {native:?} {plane:?} {expected:?}");
        }
    }
}

/// The reported properties belong to the projection that was asked for.
#[test]
fn properties_after_setup() {
    for case in &CASES {
        let projection = builder(case).build().unwrap();
        let code = case.0;
        assert_eq!(projection.code(), code);
        assert_eq!(projection.category(), code.category(), "{code}");
        assert_eq!(
            projection.parameter_range(),
            code.parameter_range(),
            "{code}"
        );
        for &(m, value) in case.1 {
            assert_eq!(projection.parameter(m), Some(value), "{code}");
        }
        assert_eq!(code.as_str().parse(), Ok(code));
    }

    // Default parameters are filled in, and Bonne at the equator is SFL.
    let healpix = Projection::new(ProjectionCode::Hpx).unwrap();
    assert_eq!(healpix.parameter(1), Some(4.0));
    assert_eq!(healpix.parameter(2), Some(3.0));
    assert_eq!(healpix.parameter(3), None);
    let bonne = Projection::builder(ProjectionCode::Bon).parameter(1, 0.0);
    assert_eq!(bonne.build().unwrap().code(), ProjectionCode::Sfl);
}

/// The default radius may be given explicitly, for every projection.
#[test]
fn explicit_default_radius() {
    let native = [[20.0, 60.0], [-100.0, 50.0]];
    for case in &CASES {
        let default = builder(case).build().unwrap();
        assert_eq!(default.r0(), DEGREE, "{}", case.0);
        let explicit = builder(case).r0(default.r0()).build().unwrap();
        assert_eq!(
            explicit.native_to_plane(&native),
            default.native_to_plane(&native),
            "{}",
            case.0
        );
    }
}

/// `r0` scales the plane, and an offset moves it by a constant.
#[test]
fn radius_and_fiducial_point() {
    let native = grid(80, 50);
    for case in &CASES {
        let code = case.0;
        let Points { coords: plane, .. } = builder(case)
            .build()
            .unwrap()
            .native_to_plane(&native)
            .unwrap();
        let mut variants = Vec::new();
        if cfg!(wcslib_fixes) || !matches!(code, ProjectionCode::Hpx | ProjectionCode::Cod) {
            variants.push((builder(case).r0(100.0), 100.0 / DEGREE));
        }
        if cfg!(wcslib_fixes) || code != ProjectionCode::Hpx {
            variants.push((builder(case).fiducial_point([30.0, 60.0]), 1.0));
        }
        for (variant, scale) in variants {
            let projection = variant.build().unwrap();
            let [x0, y0] = projection.offset();
            let Points { coords: moved, .. } = projection.native_to_plane(&native).unwrap();
            for (plane, moved) in plane.iter().zip(&moved) {
                let dx = moved[0] + x0 - plane[0] * scale;
                let dy = moved[1] + y0 - plane[1] * scale;
                assert!(dx.hypot(dy) < 1e-9, "{code} {plane:?} {moved:?}");
            }
        }
    }

    let tan = Projection::builder(ProjectionCode::Tan)
        .fiducial_point([30.0, 60.0])
        .build()
        .unwrap();
    let Points { coords: origin, .. } = tan.native_to_plane(&[[30.0, 60.0]]).unwrap();
    assert!(origin[0][0].hypot(origin[0][1]) < 1e-12, "{origin:?}");
}

#[test]
fn invalid_points_and_bounds() {
    let tan = Projection::new(ProjectionCode::Tan).unwrap();
    let points = [[0.0, 60.0], [0.0, -60.0], [f64::NAN, 60.0], [10.0, 60.0]];
    let Points {
        coords: plane,
        status,
    } = tan.native_to_plane(&points).unwrap();
    assert_eq!(status, [0, 1, 1, 0]);
    assert!(plane[1].iter().chain(&plane[2]).all(|value| value.is_nan()));
    assert!(plane[3].iter().all(|value| value.is_finite()));

    // A copy has its own checks.
    let mut open = tan.clone();
    open.set_bounds(BoundsChecks::NONE);
    assert_eq!(open.native_to_plane(&points).unwrap().status, [0, 0, 1, 0]);
    assert_eq!(tan.native_to_plane(&points).unwrap().status, [0, 1, 1, 0]);

    let mut car = Projection::new(ProjectionCode::Car).unwrap();
    assert_eq!(car.plane_to_native(&[[200.0, 0.0]]).unwrap().status, [1]);
    car.set_bounds(BoundsChecks {
        native_range: false,
        ..BoundsChecks::ALL
    });
    let Points {
        coords: native,
        status,
    } = car.plane_to_native(&[[200.0, 0.0]]).unwrap();
    assert_eq!((native[0], status[0]), ([200.0, 0.0], 0));
}

#[test]
fn rejected_settings() {
    let Err(Error::Library(error)) = Projection::new(ProjectionCode::Cop) else {
        panic!("COP needs a parameter");
    };
    assert_eq!(error.function, "prjset");
    assert_eq!(error.kind, ErrorKind::InvalidParameter);
    assert!(
        error.message.starts_with("Invalid parameters for"),
        "{error}"
    );

    // A constant polynomial can be projected but not inverted.
    let constant = Projection::builder(ProjectionCode::Zpn)
        .parameter(0, 1.0)
        .build()
        .unwrap();
    assert!(matches!(
        constant.plane_to_native(&[[0.0, 1.0]]),
        Err(Error::Library(error)) if error.kind == ErrorKind::InvalidParameter
    ));

    let tan = || Projection::builder(ProjectionCode::Tan);
    let hpx = || Projection::builder(ProjectionCode::Hpx);
    for builder in [
        tan().parameter(1, 1.0),
        hpx().parameter(30, 1.0),
        hpx().parameter(1, f64::NAN),
        tan().r0(0.0),
        tan().fiducial_point([0.0, 91.0]),
    ] {
        assert!(
            matches!(builder.build(), Err(Error::InvalidArgument(_))),
            "{builder:?}"
        );
    }
    if !cfg!(wcslib_fixes) {
        assert!(hpx().r0(1.0).build().is_err());
        assert!(hpx().fiducial_point([30.0, 0.0]).build().is_err());
    }
    assert!("XYZ".parse::<ProjectionCode>().is_err());

    let description = tan().build().unwrap().describe().unwrap();
    assert!(description.contains("gnomonic"), "{description}");
}
