//! Keywords that describe a WCS, against WCSLIB's test header `pih.keyrec`.

mod common;
#[path = "common/pih.rs"]
mod pih;

use pih::pih_cards;
use wcslib_rust::celestial::{Celestial, LatpoleUse};
use wcslib_rust::header::{ParseOptions, WcsHeader};
use wcslib_rust::keywords::{
    AuxKeywords, MatrixForm, ObserverKeywords, PvCard, SpectralFrameKeywords, TimeKeywords,
};
use wcslib_rust::projection::{ProjectionBuilder, ProjectionCode};
use wcslib_rust::{Error, PixelOrigin, Wcs, WcsParams};

fn pih(key: char) -> WcsParams {
    WcsHeader::parse_cards(&pih_cards(), &ParseOptions::default())
        .unwrap()
        .params(key)
        .unwrap()
}

/// The global keywords as printed in the header.
fn pih_time() -> TimeKeywords {
    TimeKeywords {
        timesys: "UTC".into(),
        trefpos: "TOPOCENTRE".into(),
        trefdir: "RA_NOM,DEC_NOM".into(),
        plephem: "DE405".into(),
        timeunit: "s".into(),
        dateref: "1957-02-14T15:00:00".into(),
        mjdrefi: Some(35883.0),
        mjdreff: Some(0.625),
        timeoffs: Some(0.010),
        dateobs: "1957-02-14T15:00:00".into(),
        datebeg: "1957-02-14T15:00:00".into(),
        dateavg: "1957-02-14T16:48:00".into(),
        dateend: "1957-02-14T18:36:00".into(),
        mjdobs: Some(35883.625),
        mjdbeg: Some(35883.625),
        mjdavg: Some(35883.7),
        mjdend: Some(35883.775),
        jepoch: Some(1957.125598905),
        bepoch: Some(1957.125960663),
        tstart: Some(0.0),
        tstop: Some(12960.0),
        xposure: Some(12960.0),
        telapse: Some(12960.0),
        timsyer: Some(5e-5),
        timrder: Some(1e-9),
        timedel: Some(1.0),
        timepixr: Some(0.5),
    }
}

fn pih_observer() -> ObserverKeywords {
    ObserverKeywords {
        obsgeo_x: Some(-4554231.533),
        obsgeo_y: Some(2816759.109),
        obsgeo_z: Some(-3454036.323),
        obsgeo_l: Some(148.263510),
        obsgeo_b: Some(-32.998406),
        obsgeo_h: Some(411.793),
        obsorbit: "sputnik-1957.eph".into(),
    }
}

fn pih_aux() -> AuxKeywords {
    AuxKeywords {
        rsun_ref: Some(696e6),
        dsun_obs: Some(150.7e9),
        crln_obs: Some(120.0),
        hgln_obs: Some(0.0),
        hglt_obs: Some(7.25),
        a_radius: Some(12e7),
        b_radius: Some(11e7),
        c_radius: Some(10e7),
        blon_obs: Some(155.0),
        blat_obs: Some(-33.0),
        bdis_obs: Some(137e9),
    }
}

fn pih_spectral_frame() -> SpectralFrameKeywords {
    SpectralFrameKeywords {
        ssysobs: "TOPOCENT".into(),
        velosys: Some(1500.0),
        zsource: Some(0.0025),
        ssyssrc: "LSRK".into(),
        velangl: None,
    }
}

const ERRORS: [Option<f64>; 4] = [None, None, Some(1e-11), None];

#[test]
fn reads_the_keywords_of_the_wcslib_test_header() {
    for key in [' ', 'A', 'I'] {
        let params = pih(key);
        assert_eq!(params.time_keywords(), pih_time(), "{key:?}");
        assert_eq!(params.observer_keywords(), pih_observer(), "{key:?}");
        assert_eq!(params.aux_keywords(), pih_aux(), "{key:?}");
        assert_eq!(params.image_array_column(), None);
        assert_eq!(params.pixel_list_columns(), [None; 4]);
    }

    let linear = pih('A');
    assert_eq!(
        linear.cname(),
        [
            "Right ascension (J2000)",
            "Declination (J2000)",
            "Wavelength",
            "Time offset"
        ]
    );
    assert_eq!(linear.crder(), ERRORS);
    assert_eq!(linear.csyer(), [None, None, Some(1e-12), None]);
    assert_eq!(linear.czphs(), [None; 4]);
    assert_eq!(linear.spectral_frame_keywords(), pih_spectral_frame());

    let phase = pih('I');
    assert_eq!(phase.czphs(), [None, None, None, Some(0.0)]);
    assert_eq!(phase.cperi(), [None, None, None, Some(100.0)]);
    assert_eq!(phase.spectral_frame_keywords().velangl, Some(0.0));

    assert_eq!(
        pih(' ').spectral_frame_keywords(),
        SpectralFrameKeywords::default()
    );
}

#[test]
fn written_keywords_survive_the_setup_and_do_not_change_the_transform() {
    let mut params = WcsParams::new(4).unwrap();
    params
        .set_ctype(&["RA---SIN", "DEC--SIN", "WAVE", "PHASE"])
        .unwrap();
    params.set_cdelt(&[-0.1, 0.1, 1e-3, 0.01]).unwrap();
    params.set_crval(&[150.0, -30.0, 0.2, 0.0]).unwrap();
    let pixels = [10.0, 20.0, 3.0, 5.0];
    let plain = params.clone().into_wcs().unwrap();
    let expected = plain
        .pixel_to_world(&pixels, PixelOrigin::ZeroBased)
        .unwrap();
    assert_eq!(common::bits(expected.status()), [0]);

    // A group without values is the default. WCSLIB fills in the reference
    // time.
    assert_eq!(params.time_keywords(), TimeKeywords::default());
    assert_eq!(params.aux_keywords(), AuxKeywords::default());
    assert_eq!(plain.time_keywords().mjdrefi, Some(0.0));

    let cname = [
        "x",
        "",
        "wavelength",
        "68 characters: ....................................................",
    ];
    params.set_cname(&cname).unwrap();
    params.set_crder(&ERRORS).unwrap();
    params
        .set_csyer(&[Some(1.0), None, Some(2.0), None])
        .unwrap();
    params.set_czphs(&[None, None, None, Some(3.0)]).unwrap();
    params.set_cperi(&[None, None, None, Some(4.0)]).unwrap();
    params.set_image_array_column(Some(999)).unwrap();
    params
        .set_pixel_list_columns(&[Some(1), Some(2), None, Some(7)])
        .unwrap();
    params.set_time_keywords(&pih_time()).unwrap();
    params.set_observer_keywords(&pih_observer()).unwrap();
    params
        .set_spectral_frame_keywords(&pih_spectral_frame())
        .unwrap();
    params.set_aux_keywords(&pih_aux()).unwrap();

    let wcs = params.into_wcs().unwrap().clone();
    assert_eq!(wcs.cname(), cname);
    assert_eq!(wcs.crder(), ERRORS);
    assert_eq!(wcs.csyer(), [Some(1.0), None, Some(2.0), None]);
    assert_eq!(wcs.czphs(), [None, None, None, Some(3.0)]);
    assert_eq!(wcs.cperi(), [None, None, None, Some(4.0)]);
    assert_eq!(wcs.image_array_column(), Some(999));
    assert_eq!(wcs.pixel_list_columns(), [Some(1), Some(2), None, Some(7)]);
    assert_eq!(wcs.time_keywords(), pih_time());
    assert_eq!(wcs.observer_keywords(), pih_observer());
    assert_eq!(wcs.spectral_frame_keywords(), pih_spectral_frame());
    assert_eq!(wcs.aux_keywords(), pih_aux());
    assert_eq!(
        wcs.pixel_to_world(&pixels, PixelOrigin::ZeroBased).unwrap(),
        expected
    );

    // Defaults remove all values of a group again.
    let mut params = wcs.into_params();
    params.set_time_keywords(&TimeKeywords::default()).unwrap();
    params.set_aux_keywords(&AuxKeywords::default()).unwrap();
    assert_eq!(params.time_keywords(), TimeKeywords::default());
    assert_eq!(
        params.try_clone().unwrap().aux_keywords(),
        AuxKeywords::default()
    );
}

#[test]
fn an_invalid_keyword_changes_nothing() {
    let mut params = WcsParams::new(2).unwrap();
    let mut time = pih_time();
    time.timepixr = Some(0.25);
    time.dateend = "x".repeat(69);
    assert!(matches!(
        params.set_time_keywords(&time),
        Err(Error::InvalidArgument { .. })
    ));
    assert_eq!(params.time_keywords(), TimeKeywords::default());

    let is_invalid = |result| matches!(result, Err(Error::InvalidArgument { .. }));
    assert!(is_invalid(params.set_crder(&[None])));
    assert!(is_invalid(params.set_crder(&[None, Some(f64::NAN)])));
    time = pih_time();
    time.timepixr = Some(f64::INFINITY);
    assert_eq!(
        params.set_time_keywords(&time),
        Err(Error::InvalidArgument {
            what: "timepixr",
            reason: "needs finite values"
        })
    );
    assert_eq!(params.time_keywords(), TimeKeywords::default());
    assert!(is_invalid(
        params.set_pixel_list_columns(&[Some(1), Some(0)])
    ));
    assert!(is_invalid(params.set_image_array_column(Some(1000))));
    assert_eq!(params.pixel_list_columns(), [None; 2]);

    params.set_aux_keywords(&pih_aux()).unwrap();
    let invalid = AuxKeywords {
        rsun_ref: Some(f64::NAN),
        ..AuxKeywords::default()
    };
    assert!(params.set_aux_keywords(&invalid).is_err());
    assert_eq!(params.aux_keywords(), pih_aux());
}

#[test]
fn derived_values_describe_the_wcslib_test_header() {
    // SZP with PV1_1 to PV1_4 and a PC matrix.
    let wcs = pih('A').into_wcs().unwrap();
    assert_eq!(wcs.longitude_name(), Some("RA"));
    assert_eq!(wcs.latitude_name(), Some("DEC"));
    let celestial = wcs.to_celestial().unwrap().unwrap();
    assert_eq!(celestial.reference(), [150.0, -30.0]);
    assert_eq!(celestial.fiducial_point(), [0.0, 90.0]);
    assert_eq!(celestial.lonpole(), 195.0);
    // A zenithal projection has its native pole at the reference point.
    assert_eq!(celestial.latpole(), -30.0);
    assert_eq!(celestial.latpole_use(), LatpoleUse::NotRequired);
    assert_eq!(celestial.euler_angles().native_pole_longitude(), 150.0);
    assert_eq!(celestial.euler_angles().native_pole_colatitude(), 120.0);
    assert_eq!(celestial.euler_angles().celestial_pole_longitude(), 195.0);
    assert!(!celestial.has_offset() && !celestial.preserves_latitude());
    let projection = wcs.to_projection().unwrap().unwrap();
    assert_eq!(projection.code(), ProjectionCode::Szp);
    assert_eq!(projection.name(), "slant zenithal perspective");
    assert_eq!(
        [1, 2, 3].map(|m| projection.parameter(m)),
        [Some(0.0), Some(180.0), Some(45.0)]
    );
    assert_eq!(
        wcs.spectral_type().unwrap().unwrap().to_string(),
        "WAVE-F2W"
    );

    // ZPN with a CD matrix.
    let wcs = pih('I').into_wcs().unwrap();
    assert_eq!(wcs.matrix_form(), MatrixForm::Cd);
    let projection = wcs.to_projection().unwrap().unwrap();
    assert_eq!(projection.code(), ProjectionCode::Zpn);
    assert_eq!(projection.parameter(3), Some(0.333333333));
    let linear = wcs.to_linear().unwrap();
    let (forward, inverse) = (linear.matrix(), linear.inverse_matrix());
    assert!(!linear.is_unity() && linear.is_affine());
    assert_eq!(forward[..2], [-0.086602540, -0.05]);
    assert_eq!(forward[15], 0.01);
    for i in 0..4 {
        for j in 0..4 {
            let product: f64 = (0..4)
                .map(|k| forward[4 * i + k] * inverse[4 * k + j])
                .sum();
            let unit = f64::from(u8::from(i == j));
            assert!((product - unit).abs() < 1e-14, "{i} {j}: {product}");
        }
    }
}

#[test]
fn a_linear_wcs_has_scales_and_no_celestial_values() {
    let mut params = WcsParams::new(2).unwrap();
    params.set_cdelt(&[0.5, -4.0]).unwrap();
    let wcs = params.into_wcs().unwrap();
    assert_eq!(wcs.longitude_name(), None);
    assert!(wcs.to_celestial().unwrap().is_none());
    assert!(wcs.to_projection().unwrap().is_none());
    assert_eq!(wcs.spectral_type(), Ok(None));
    let linear = wcs.to_linear().unwrap();
    assert_eq!(linear.matrix(), [0.5, 0.0, 0.0, -4.0]);
    assert_eq!(linear.inverse_matrix(), [2.0, 0.0, 0.0, -0.25]);
    assert!(linear.is_unity() && linear.is_affine());
}

/// The setup of a whole WCS against a celestial transformation on its own.
#[test]
fn celestial_part_agrees_with_a_standalone_transformation() {
    use LatpoleUse::{Disambiguation, Specification};
    // CRVAL, LONPOLE, LATPOLE, PV1_1 and PV1_2 with an offset, use of LATPOLE,
    // and whether the native and celestial axes coincide.
    let cases = [
        ([10.0, 0.0], 0.0, 90.0, None, Disambiguation, true),
        ([10.0, 40.0], 30.0, 30.0, None, Disambiguation, false),
        ([10.0, 0.0], 90.0, 45.0, None, Specification, false),
        (
            [10.0, 20.0],
            80.0,
            30.0,
            Some([20.0, 5.0]),
            Disambiguation,
            false,
        ),
    ];
    for (crval, lonpole, latpole, fiducial, latpole_use, preserves_latitude) in cases {
        let mut params = WcsParams::new(2).unwrap();
        params.set_ctype(&["GLON-CAR", "GLAT-CAR"]).unwrap();
        params.set_crval(&crval).unwrap();
        params.set_lonpole(Some(lonpole)).unwrap();
        params.set_latpole(latpole).unwrap();
        let mut builder = Celestial::builder(ProjectionBuilder::new(ProjectionCode::Car), crval)
            .lonpole(lonpole)
            .latpole(latpole);
        if let Some([phi0, theta0]) = fiducial {
            let card = |index, value| PvCard {
                fits_axis: 1,
                index,
                value,
            };
            params
                .set_pv(&[card(0, 1.0), card(1, phi0), card(2, theta0)])
                .unwrap();
            builder = builder.phi0(phi0).theta0(theta0).offset();
        }
        let wcs = params.into_wcs().unwrap();
        let expected = builder.build().unwrap();
        let actual = wcs.to_celestial().unwrap().unwrap();
        assert_eq!(actual.reference(), crval);
        assert_eq!(actual.lonpole(), lonpole);
        assert_eq!(actual.latpole(), expected.latpole());
        assert_eq!(actual.latpole_use(), latpole_use);
        assert_eq!(actual.fiducial_point(), fiducial.unwrap_or([0.0, 0.0]));
        assert_eq!(actual.has_offset(), fiducial.is_some());
        assert_eq!(actual.euler_angles(), expected.euler_angles());
        assert_eq!(actual.preserves_latitude(), preserves_latitude);
        assert_eq!(expected.latpole_use(), latpole_use);
        assert_eq!(expected.preserves_latitude(), preserves_latitude);
        assert_eq!(
            wcs.to_projection().unwrap().unwrap().offset(),
            expected.to_projection().unwrap().offset()
        );
    }
}

#[test]
fn linear_celestial_axes_have_types_but_no_projection() {
    let mut params = WcsParams::new(2).unwrap();
    params.set_ctype(&["DEC", "RA"]).unwrap();
    let wcs = params.into_wcs().unwrap();
    assert_eq!(
        [wcs.longitude_axis(), wcs.latitude_axis()],
        [Some(1), Some(0)]
    );
    assert_eq!(
        [wcs.longitude_name(), wcs.latitude_name()],
        [Some("RA"), Some("DEC")]
    );
    assert!(wcs.to_celestial().unwrap().is_none());
    assert!(wcs.to_projection().unwrap().is_none());
}

/// WCSLIB applies `CDELT` after a distortion that follows the matrix.
#[test]
fn a_sequent_distortion_leaves_the_scales_out_of_the_matrix() {
    let header = "\
CTYPE1  = 'RA---TPV'
CTYPE2  = 'DEC--TPV'
CRVAL1  = 83.0
CRVAL2  = 22.0
CDELT1  = -0.5
CDELT2  = 0.25
PV1_1   = 1.0
PV1_4   = 0.001
PV2_1   = 1.0
";
    let rotation = "PC1_1   = 0.0\nPC1_2   = 2.0\nPC2_1   = -4.0\nPC2_2   = 0.0\n";
    for (matrix, forward, inverse) in [
        ("", [1.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0]),
        (rotation, [0.0, 2.0, -4.0, 0.0], [0.0, -0.25, 0.5, 0.0]),
    ] {
        let cards = common::cards(&format!("{header}{matrix}"));
        let wcs = Wcs::from_header_cards(&cards).unwrap();
        let linear = wcs.to_linear().unwrap();
        assert_eq!(linear.matrix(), forward);
        assert_eq!(linear.inverse_matrix(), inverse);
        assert_eq!(linear.is_unity(), matrix.is_empty());
        assert!(!linear.is_affine());
    }
}

#[test]
fn reads_jdref_and_converts_the_errors_of_an_axis() {
    let header = "\
CTYPE1  = 'FREQ'
CUNIT1  = 'MHz'
CRVAL1  = 1420.0
CDELT1  = 0.5
CRDER1  = 0.25
CSYER1  = 0.5
JDREF   = 2435884.125
";
    let params = WcsParams::from_header_cards(&common::cards(header)).unwrap();
    let time = params.time_keywords();
    assert_eq!([time.mjdrefi, time.mjdreff], [Some(35883.0), Some(0.625)]);

    let wcs = params.into_wcs().unwrap();
    assert_eq!(wcs.cunit(), ["Hz"]);
    assert_eq!(wcs.crder(), [Some(2.5e5)]);
    assert_eq!(wcs.csyer(), [Some(5e5)]);
}
