//! Celestial transformations against separate projection and rotation steps,
//! and against known values.

mod common;

use wcslib_rust::celestial::{Celestial, CelestialBuilder, LatpoleUse};
use wcslib_rust::error::ErrorKind;
use wcslib_rust::projection::{BoundsChecks, Projection, ProjectionBuilder, ProjectionCode};
use wcslib_rust::{Error, Status};

fn grid() -> Vec<[f64; 2]> {
    (-18..=18)
        .flat_map(|y| (-18..=18).map(move |x| [f64::from(x) * 2.5, f64::from(y) * 2.5]))
        .collect()
}

fn car(reference: [f64; 2]) -> CelestialBuilder {
    Celestial::builder(ProjectionBuilder::new(ProjectionCode::Car), reference)
}

/// `Celestial` equals `Projection` followed by the rotation, and closes.
#[test]
fn agrees_with_projection_and_rotation() {
    let zpn = Projection::builder(ProjectionCode::Zpn)
        .parameter(1, 0.95)
        .parameter(2, -0.025)
        .parameter(3, -0.15833);
    let conic = Projection::builder(ProjectionCode::Coe)
        .parameter(1, 60.0)
        .parameter(2, 15.0);
    let plain = |code| ProjectionBuilder::new(code);
    let cases = [
        Celestial::builder(plain(ProjectionCode::Tan), [83.6, 22.0]),
        Celestial::builder(plain(ProjectionCode::Tan), [83.6, 22.0]).lonpole(150.0),
        Celestial::builder(plain(ProjectionCode::Sin), [0.0, 90.0]),
        Celestial::builder(zpn, [-120.0, -67.0]),
        Celestial::builder(conic, [266.4, -29.0]).latpole(-90.0),
        Celestial::builder(plain(ProjectionCode::Ait), [266.4, -29.0]),
        Celestial::builder(plain(ProjectionCode::Ait), [266.4, -29.0])
            .phi0(20.0)
            .theta0(10.0)
            .offset(),
        car([10.0, 0.0]),
        car([10.0, 30.0]).lonpole(30.0),
        Celestial::builder(plain(ProjectionCode::Hpx), [0.0, 0.0]),
    ];
    let plane = grid();
    for case in cases {
        let celestial = case.build().unwrap();
        let points = celestial.plane_to_sky(&plane).unwrap();
        assert!(points.status().contains(&Status::VALID), "{case:?}");

        let projection = celestial.to_projection().unwrap();
        let native = projection.plane_to_native(&plane).unwrap();
        let status = native.status();
        let sky = celestial.euler_angles().native_to_sky(native.values());
        assert_eq!(points.status(), status, "{case:?}");
        let valid = |rows: &[[f64; 2]]| -> Vec<[f64; 2]> {
            rows.iter()
                .zip(status)
                .filter(|(_, status)| status.is_valid())
                .map(|(row, _)| *row)
                .collect()
        };
        assert_eq!(valid(points.values()), valid(&sky), "{case:?}");
        assert_eq!(valid(points.native()), valid(native.values()), "{case:?}");

        let back = celestial.sky_to_plane(&valid(points.values())).unwrap();
        for (plane, back) in valid(&plane).iter().zip(back.values()) {
            let distance = (plane[0] - back[0]).hypot(plane[1] - back[1]);
            assert!(distance < 1e-9, "{case:?} {plane:?} {back:?}");
        }
    }
}

/// The reference point is the origin of the plane, east is to positive x
/// (native longitude 90), and the pole follows from the FITS rules.
#[test]
fn known_values() {
    // At the pole TAN is a radial map, by default with LONPOLE = 0.
    let pole = Celestial::new(ProjectionCode::Tan, [0.0, 90.0]).unwrap();
    assert_eq!(pole.lonpole(), 0.0);
    assert_eq!(pole.latpole(), 90.0);
    let points = pole.sky_to_plane(&[[0.0, 90.0], [90.0, 45.0]]).unwrap();
    let radius = 180.0 / std::f64::consts::PI;
    assert_eq!(points.values()[0], [0.0, 0.0]);
    assert!((points.values()[1][0].hypot(points.values()[1][1]) - radius).abs() < 1e-12);

    // Away from the pole: one step in x is east, one step in y is north.
    let tan = Celestial::new(ProjectionCode::Tan, [83.6, 22.0]).unwrap();
    assert_eq!((tan.lonpole(), tan.latpole()), (180.0, 22.0));
    let sky = tan.plane_to_sky(&[[1e-4, 0.0], [0.0, 1e-4]]).unwrap();
    let sky = sky.values();
    let east = (sky[0][0] - 83.6) * 22.0_f64.to_radians().cos();
    assert!((east - 1e-4).abs() < 1e-12, "{sky:?}");
    assert!((sky[1][1] - 22.0 - 1e-4).abs() < 1e-12, "{sky:?}");

    // CAR on the equator is the identity up to the reference longitude, and
    // the southern pole with LONPOLE = 180 turns it by half a circle.
    let identity = car([10.0, 0.0]).build().unwrap();
    assert_eq!(identity.lonpole(), 0.0);
    assert!(identity.preserves_latitude());
    let sky = identity.plane_to_sky(&[[20.0, 30.0]]).unwrap();
    assert_eq!(sky.values(), [[30.0, 30.0]]);
    let turned = car([10.0, 0.0])
        .lonpole(180.0)
        .latpole(-90.0)
        .build()
        .unwrap();
    let sky = turned.plane_to_sky(&[[5.0, 30.0]]).unwrap().values()[0];
    assert!(
        (sky[0] - 5.0).abs() < 1e-12 && (sky[1] + 30.0).abs() < 1e-12,
        "{sky:?}"
    );
}

#[test]
fn latpole_and_fiducial_point() {
    let unique = Celestial::new(ProjectionCode::Tan, [0.0, 45.0]).unwrap();
    assert_eq!(unique.latpole_use(), LatpoleUse::NotRequired);

    // Two solutions: sin(lat0) = cos(LONPOLE) * cos(pole).
    let pole = (0.5 / 30.0_f64.to_radians().cos()).acos().to_degrees();
    for (latpole, expected) in [(90.0, pole), (-90.0, -pole)] {
        let celestial = car([0.0, 30.0]).lonpole(30.0).latpole(latpole).build();
        let celestial = celestial.unwrap();
        assert_eq!(celestial.latpole_use(), LatpoleUse::Disambiguation);
        assert!((celestial.latpole() - expected).abs() < 1e-12);
    }

    let free = car([0.0, 0.0]).lonpole(90.0).latpole(40.0).build().unwrap();
    assert_eq!(free.latpole_use(), LatpoleUse::Specification);
    assert_eq!(free.latpole(), 40.0);

    let shifted = car([50.0, 20.0])
        .phi0(30.0)
        .theta0(10.0)
        .offset()
        .build()
        .unwrap();
    assert!(shifted.has_offset());
    assert_eq!(shifted.fiducial_point(), [30.0, 10.0]);
    let origin = shifted.plane_to_sky(&[[0.0, 0.0]]).unwrap();
    assert!((origin.values()[0][0] - 50.0).abs() < 1e-12);
    assert!((origin.values()[0][1] - 20.0).abs() < 1e-12);
    assert_eq!(origin.native(), [[30.0, 10.0]]);
}

#[test]
fn invalid_points() {
    let tan = Celestial::new(ProjectionCode::Tan, [0.0, 90.0]).unwrap();
    let sky = [[0.0, 80.0], [0.0, -80.0], [0.0, 100.0], [f64::NAN, 80.0]];
    let points = tan.clone().sky_to_plane(&sky).unwrap();
    assert_eq!(common::invalid(points.status()), [0, 1, 1, 1]);
    // 10 degrees from the pole. With LONPOLE = 0, the sky longitude 0 has the
    // native longitude 180, which is the direction of y.
    let radius = 10.0_f64.to_radians().tan().to_degrees();
    let Some(Ok([x, y])) = points.get(0) else {
        panic!("{points:?}");
    };
    assert!(x.abs() < 1e-12 && (y - radius).abs() < 1e-12);
    assert!(matches!(points.get(1), Some(Err(_))));
    assert_eq!((points.len(), points.is_empty()), (4, false));
    assert!(points.rows().eq(points.clone().into_points().rows()));
    assert!(
        points.values()[1..]
            .iter()
            .flatten()
            .all(|value| value.is_nan())
    );
    assert!(
        points.native()[1..]
            .iter()
            .flatten()
            .all(|value| value.is_nan())
    );
    assert!(
        tan.sky_to_plane_into(&sky, &mut [], &mut [], &mut [])
            .is_err()
    );

    let sin = Celestial::new(ProjectionCode::Sin, [0.0, 0.0]).unwrap();
    let points = sin.plane_to_sky(&[[0.0, 0.0], [60.0, 0.0]]).unwrap();
    assert_eq!(common::invalid(points.status()), [0, 1]);
    assert!(points.values()[1][0].is_nan());
}

#[test]
fn rejected_settings() {
    let library = |builder: CelestialBuilder| match builder.build() {
        Err(Error::Library(error)) => error,
        other => panic!("{builder:?} gave {other:?}"),
    };
    let error = library(Celestial::builder(
        ProjectionBuilder::new(ProjectionCode::Bon),
        [0.0, 0.0],
    ));
    assert_eq!(
        (error.function, error.kind),
        ("celset", ErrorKind::InvalidParameter)
    );

    // With the reference on the native equator and LONPOLE = 90 the pole is
    // defined only for a reference at latitude 0.
    let error = library(car([0.0, 10.0]).lonpole(90.0));
    assert_eq!(error.kind, ErrorKind::InvalidTransformation);
    assert!(error.message.contains("lat0 == 0 is required"), "{error}");

    let tan = || ProjectionBuilder::new(ProjectionCode::Tan);
    for builder in [
        car([0.0, 91.0]),
        car([0.0, 0.0]).lonpole(f64::NAN),
        car([0.0, 0.0]).phi0(10.0).offset(),
        Celestial::builder(tan().fiducial_point([0.0, 80.0]), [0.0, 0.0]),
    ] {
        assert!(
            matches!(builder.build(), Err(Error::InvalidArgument { .. })),
            "{builder:?}"
        );
    }

    // A constant polynomial fails for all points.
    let constant = ProjectionBuilder::new(ProjectionCode::Zpn).parameter(0, 1.0);
    let constant = Celestial::builder(constant, [0.0, 90.0]).build().unwrap();
    assert!(matches!(
        constant.plane_to_sky(&[[0.0, 1.0]]),
        Err(Error::Library(error))
            if (error.function, error.kind) == ("celx2s", ErrorKind::InvalidParameter)
    ));

    let description = car([0.0, 0.0]).build().unwrap().describe().unwrap();
    assert!(description.contains("plate caree"), "{description}");
}

#[test]
fn bounds_checks_can_change() {
    // At native latitude -10 a point is on the far side of TAN.
    let mut tan = Celestial::new(ProjectionCode::Tan, [0.0, 90.0]).unwrap();
    let far = [[30.0, -10.0]];
    assert!(!tan.sky_to_plane(&far).unwrap().all_valid());
    tan.set_bounds_checks(BoundsChecks::NONE);
    let points = tan.sky_to_plane(&far).unwrap();
    assert_eq!(common::invalid(points.status()), [0]);
    assert!(points.values()[0].iter().all(|value| value.is_finite()));
    assert_eq!(
        tan.to_projection().unwrap().bounds_checks(),
        BoundsChecks::NONE
    );
    tan.set_bounds_checks(BoundsChecks::ALL);
    assert!(!tan.sky_to_plane(&far).unwrap().all_valid());
}
