//! Keywords that describe a WCS, against WCSLIB's test header `pih.keyrec`.

mod common;

use common::keyrec_cards;
use wcslib_rust::params_ext::{AuxKeywords, ObserverKeywords, SpectralFrameKeywords, TimeKeywords};
use wcslib_rust::{Error, PixelOrigin, WcsParams};

/// Read one representation of the test header without the cards that strict
/// parsing refuses: older conventions, and the incomplete representation X.
fn pih(key: char) -> WcsParams {
    const REFUSED: [&str; 24] = [
        "CROTA2", "EPOCH", "VELREF", "RESTFREQ", "PROJP0", "PROJP1", "PROJP2", "VSOURCEI",
        "CROTA2I", "EPOCHI", "VELREFI", "LONPOLEX", "LATPOLEX", "RESTFRQX", "RESTWAVX", "WCSNAMEX",
        "RADESYSX", "EQUINOXX", "SPECSYSX", "SSYSOBSX", "VELOSYSX", "ZSOURCEX", "SSYSSRCX",
        "VELANGLX",
    ];
    let mut cards = keyrec_cards("pih.keyrec");
    let count = cards.len();
    cards.retain(|card| !REFUSED.contains(&str::from_utf8(&card[..8]).unwrap().trim_end()));
    assert_eq!(cards.len(), count - REFUSED.len());
    WcsParams::from_fits_cards_with_key(&cards, key).unwrap()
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
        assert_eq!(params.colnum(), None);
        assert_eq!(params.colax(), [None; 4]);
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
    let plain = params.clone().set().unwrap();
    let expected = plain
        .pixel_to_world(&pixels, PixelOrigin::ZeroBased)
        .unwrap();
    assert_eq!(expected.status, [0]);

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
    params.set_colnum(Some(999)).unwrap();
    params
        .set_colax(&[Some(1), Some(2), None, Some(7)])
        .unwrap();
    params.set_time_keywords(&pih_time()).unwrap();
    params.set_observer_keywords(&pih_observer()).unwrap();
    params
        .set_spectral_frame_keywords(&pih_spectral_frame())
        .unwrap();
    params.set_aux_keywords(&pih_aux()).unwrap();

    let wcs = params.set().unwrap().clone();
    assert_eq!(wcs.cname(), cname);
    assert_eq!(wcs.crder(), ERRORS);
    assert_eq!(wcs.csyer(), [Some(1.0), None, Some(2.0), None]);
    assert_eq!(wcs.czphs(), [None, None, None, Some(3.0)]);
    assert_eq!(wcs.cperi(), [None, None, None, Some(4.0)]);
    assert_eq!(wcs.colnum(), Some(999));
    assert_eq!(wcs.colax(), [Some(1), Some(2), None, Some(7)]);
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
        Err(Error::InvalidArgument(_))
    ));
    assert_eq!(params.time_keywords(), TimeKeywords::default());

    let is_invalid = |result| matches!(result, Err(Error::InvalidArgument(_)));
    assert!(is_invalid(params.set_crder(&[None])));
    assert!(is_invalid(params.set_colax(&[Some(1), Some(0)])));
    assert!(is_invalid(params.set_colnum(Some(1000))));
    assert_eq!(params.colax(), [None; 2]);
}

/// Both need a fix of WCSLIB 8.10.
#[cfg(wcslib_fixes)]
#[test]
#[ignore = "needs the fixes of the keywords branch in the WCSLIB submodule"]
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
    let params = WcsParams::from_fits_cards(&common::cards(header)).unwrap();
    let time = params.time_keywords();
    assert_eq!([time.mjdrefi, time.mjdreff], [Some(35883.0), Some(0.625)]);

    let wcs = params.set().unwrap();
    assert_eq!(wcs.cunit(), ["Hz"]);
    assert_eq!(wcs.crder(), [Some(2.5e5)]);
    assert_eq!(wcs.csyer(), [Some(5e5)]);
}
