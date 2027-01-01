//! The common tasks, as short as a user can write them.

mod common;

use common::{cards, keyrec_cards};
use wcslib::error::CoordinateError;
use wcslib::keywords::{PsCard, PvCard};
use wcslib::spectral::{RestValue, Spectral};
use wcslib::tabular::{TableAxis, Tabular};
use wcslib::{CelestialWcs, Error, PixelOrigin, Wcs, WcsParams, library};

const FITS: PixelOrigin = PixelOrigin::OneBased;
const ZERO: PixelOrigin = PixelOrigin::ZeroBased;

fn assert_near(actual: &[f64], expected: &[f64], tolerance: f64) {
    assert_eq!(actual.len(), expected.len());
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() <= tolerance, "expected {e}, got {a}");
    }
}

#[test]
fn one_pixel_to_the_sky_and_back() -> Result<(), Error> {
    let bytes = cards(include_str!("../examples/tan.hdr")).concat();

    let wcs = CelestialWcs::from_header_bytes(&bytes)?;
    let [ra, dec] = wcs.pixel_to_world_one([127.5, 127.5], ZERO)?;
    let [x, y] = wcs.world_to_pixel_one([ra, dec], ZERO)?;

    assert_near(&[ra, dec, x, y], &[83.0, 22.0, 127.5, 127.5], 1e-10);
    // A row of a batch works with the error of this crate too.
    let [ra, _] = wcs
        .pixel_to_world(&[[127.5, 127.5]], ZERO)?
        .get(0)
        .unwrap()?;
    assert_near(&[ra], &[83.0], 1e-10);
    Ok(())
}

#[test]
fn a_wcs_built_by_hand() -> Result<(), Error> {
    let wcs = Wcs::builder(2)
        .ctype(["RA---TAN", "DEC--TAN"])
        .crpix([512.5, 512.5])
        .crval([83.63, 22.01])
        .cdelt([-0.01, 0.01])
        .build()?;

    let [ra, dec] = wcs.pixel_to_world_one([512.5, 612.5], FITS)?;
    // North on the meridian, TAN has an offset of atan(1 degree).
    let north = 1_f64.to_radians().atan().to_degrees();
    assert_near(&[ra, dec], &[83.63, 22.01 + north], 1e-10);
    assert_eq!(
        wcs.to_string(),
        "Axis 1: CTYPE 'RA---TAN' CUNIT 'deg' CRPIX 512.5 CRVAL 83.63 CDELT -0.01\n\
         Axis 2: CTYPE 'DEC--TAN' CUNIT 'deg' CRPIX 512.5 CRVAL 22.01 CDELT 0.01"
    );
    Ok(())
}

#[test]
fn an_image_with_a_sip_distortion() -> Result<(), Error> {
    let header = "NAXIS   = 2\nCTYPE1  = 'RA---TAN-SIP'\nCTYPE2  = 'DEC--TAN-SIP'\n\
                  CRPIX1  = 101.0\nCRPIX2  = 101.0\nCRVAL1  = 83.0\nCRVAL2  = 22.0\n\
                  CD1_1   = -0.01\nCD2_2   = 0.01\n\
                  A_ORDER = 2\nB_ORDER = 2\nB_0_2   = 1.0E-4";
    let bytes = cards(header).concat();

    let wcs = CelestialWcs::from_header_bytes(&bytes)?;
    let [ra, dec] = wcs.pixel_to_world_one([100.0, 200.0], ZERO)?;

    // 100 pixels up, and 1e-4 * 100^2 = 1 pixel of distortion.
    let north = 1.01_f64.to_radians().atan().to_degrees();
    assert_near(&[ra, dec], &[83.0, 22.0 + north], 1e-10);
    let pixel = wcs.world_to_pixel_one([ra, dec], ZERO)?;
    assert_near(&pixel, &[100.0, 200.0], 1e-8);
    Ok(())
}

/// The header of an image from the cards of a cube: without the cards that
/// name an axis above 2, and with the sky axes in either order.
fn image(cards: &[[u8; 80]], swap: bool) -> Vec<[u8; 80]> {
    const AXIS_KEYS: [&str; 4] = ["CTYPE", "CRVAL", "CD", "PV"];
    let mut image = Vec::new();
    for card in cards {
        let text = str::from_utf8(card).unwrap();
        if text.starts_with("NAXIS ") {
            image.extend(common::cards("NAXIS   = 2"));
            continue;
        }
        let root = text.find(|c: char| c.is_ascii_digit() || c == ' ').unwrap();
        let is_axis = AXIS_KEYS.contains(&&text[..root]);
        let has_number = is_axis || ["NAXIS", "CRPIX", "CUNIT", "CDELT"].contains(&&text[..root]);
        if has_number && matches!(card[root], b'3' | b'4') {
            continue;
        }
        let mut card = *card;
        if swap && is_axis && card[root].is_ascii_digit() {
            // The world axis is the first number of all these keywords.
            card[root] = b'1' + b'2' - card[root];
        }
        image.push(card);
    }
    image
}

/// The typed image agrees with the general WCS, for distortions before (SIP)
/// and after (TPV) the matrix and for both orders of the sky axes.
#[test]
fn distorted_images_agree_with_the_general_wcs() {
    for (name, corner) in [("SIP.keyrec", 256.0), ("TPV7.keyrec", 8192.0)] {
        let header = keyrec_cards(name);
        for swap in [false, true] {
            let header = image(&header, swap);
            let wcs = Wcs::from_header_cards(&header).unwrap();
            let sky = CelestialWcs::from_header_cards(&header).unwrap();
            let axes = sky.celestial_axis_indices();
            assert_eq!(axes, if swap { [1, 0] } else { [0, 1] }, "{name}");
            assert!(sky.longitude_ctype().starts_with("RA---TAN"), "{name}");

            let pixels: Vec<[f64; 2]> = (0..400)
                .map(|i| [i % 20, i / 20].map(|step| 1.0 + f64::from(step) / 19.0 * corner))
                .collect();
            let world = wcs.pixel_to_world(pixels.as_flattened(), FITS).unwrap();
            let rows = sky.pixel_to_world(&pixels, FITS).unwrap();
            let sky_rows: Vec<[f64; 2]> = rows.rows().map(Result::unwrap).collect();
            for (general, row) in world.rows().zip(&sky_rows) {
                assert_eq!(&axes.map(|axis| general.unwrap()[axis]), row, "{name}");
            }

            let back = wcs.world_to_pixel(world.values(), FITS).unwrap();
            let rows = sky.world_to_pixel(&sky_rows, FITS).unwrap();
            for ((general, row), pixel) in back.rows().zip(rows.rows()).zip(&pixels) {
                assert_eq!(general.unwrap(), row.unwrap(), "{name}");
                assert_near(general.unwrap(), pixel, 1e-6);
            }

            let one = sky.pixel_to_world_one(pixels[27], FITS).unwrap();
            assert_eq!(one, sky_rows[27], "{name}");
            let one = sky.world_to_pixel_one(one, FITS).unwrap();
            assert_near(&one, &pixels[27], 1e-6);
        }
    }
}

#[test]
fn one_invalid_point_is_an_error() {
    let wcs = Wcs::builder(2)
        .ctype(["DEC--SIN", "RA---SIN"])
        .crval([22.0, 83.0])
        .build()
        .unwrap();
    assert!(matches!(
        wcs.pixel_to_world_one([90.0, 0.0], FITS),
        Err(Error::Coordinate(CoordinateError::InvalidCoordinate { status }))
            if status.axes().eq([0, 1])
    ));
    assert_eq!(
        wcs.pixel_to_world_one([0.0, f64::NAN], FITS),
        Err(Error::Coordinate(CoordinateError::NonFiniteInput))
    );
    for result in [
        wcs.pixel_to_world_one([0.0; 3], FITS).err(),
        wcs.world_to_pixel_one([0.0; 1], FITS).err(),
        wcs.world_to_pixel_one([], FITS).err(),
    ] {
        assert!(matches!(result, Some(Error::InvalidArgument { .. })));
    }

    let sky = CelestialWcs::try_from(wcs).unwrap();
    assert_eq!(
        sky.pixel_to_world_one([f64::NAN, 0.0], ZERO),
        Err(Error::Coordinate(CoordinateError::NonFiniteInput))
    );
}

#[test]
fn celestial_wcs_takes_one_sky_position_per_pixel() {
    let build = |ctype: [&str; 2]| CelestialWcs::try_from(Wcs::builder(2).ctype(ctype).build()?);
    for ctype in [["RA", "DEC"], ["HPLN", "HPLT"], ["GLON-TSC", "GLAT-TSC"]] {
        assert!(build(ctype).is_ok(), "{ctype:?}");
    }
    for ctype in [
        ["RA", "GLAT"],
        ["GLON", "ELAT"],
        ["HPLN", "HGLT"],
        ["RA", "FREQ"],
        ["FREQ", "STOKES"],
    ] {
        assert!(
            matches!(build(ctype), Err(Error::Unsupported(_))),
            "{ctype:?}"
        );
    }
    let logarithmic = Wcs::builder(2)
        .ctype(["RA---LOG", "DEC--LOG"])
        .crval([1.0, 1.0]);
    assert!(matches!(
        CelestialWcs::try_from(logarithmic.build().unwrap()),
        Err(Error::Unsupported(_))
    ));
    let cube = Wcs::builder(3).ctype(["RA---TAN", "DEC--TAN", "FREQ"]);
    assert!(CelestialWcs::try_from(cube.build().unwrap()).is_err());

    // Linear axes: no wrap in longitude, and no position beyond the pole.
    let linear = build(["GLAT", "GLON"]).unwrap();
    let beyond = Err(CoordinateError::LatitudeOutOfRange);
    assert_eq!(
        linear
            .pixel_to_world(&[[2.0, 400.0], [90.0, 0.0], [100.0, 30.0]], FITS)
            .unwrap()
            .rows()
            .collect::<Vec<_>>(),
        [Ok([400.0, 2.0]), Ok([0.0, 90.0]), beyond]
    );
    assert_eq!(
        linear.pixel_to_world_one([100.0, 30.0], FITS),
        Err(CoordinateError::LatitudeOutOfRange.into())
    );
}

#[test]
fn status_of_a_sky_image_is_about_its_input() {
    // The pixel that leads beyond the pole is on the first FITS axis.
    let linear = Wcs::builder(2).ctype(["DEC", "RA"]).crval([80.0, 0.0]);
    let linear = CelestialWcs::try_from(linear.build().unwrap()).unwrap();
    let beyond = linear.pixel_to_world(&[[50.0, 1.0]], FITS).unwrap();
    assert!(beyond.status()[0].axes().eq([0, 1]));
    assert_eq!(
        beyond.status()[0].error(),
        Some(CoordinateError::LatitudeOutOfRange)
    );
    // In the other direction, the latitude is the second element.
    let input = [[1.0, 91.0], [f64::NAN, 1.0], [1.0, f64::NAN]];
    let pixels = linear.world_to_pixel(&input, FITS).unwrap();
    assert_eq!(common::bits(pixels.status()), [0b10, 0b01, 0b10]);

    // An overflow is no rejection.
    let steep = Wcs::builder(2).ctype(["RA", "DEC"]).cdelt([1e300, 1.0]);
    let steep = CelestialWcs::try_from(steep.build().unwrap()).unwrap();
    let row = steep.pixel_to_world_one([1e10, 1.0], FITS);
    assert_eq!(
        row,
        Err(Error::Coordinate(CoordinateError::NonFiniteOutput))
    );
}

/// The two ways out that the documentation of `CelestialWcs` gives.
#[test]
fn distortion_parameters_of_a_tan_projection() {
    let sip = "A_ORDER = 2\nB_ORDER = 2\nB_0_2   = 1.0E-4\n";
    let header = |code: &str, more: &str| {
        cards(&format!(
            "CTYPE1  = 'RA---{code}'\nCTYPE2  = 'DEC--{code}'\n\
             CD1_1   = -0.01\nCD2_2   = 0.01\n{more}"
        ))
    };
    let pv = "PV1_1   = 1.0\nPV1_5   = 0.01\nPV2_1   = 1.0\nPV2_5   = 0.02\n";
    let sky = |params: WcsParams| {
        let wcs = CelestialWcs::try_from(params.into_wcs().unwrap()).unwrap();
        wcs.pixel_to_world_one([50.0, 80.0], FITS).unwrap()
    };
    let read = |cards: &[[u8; 80]]| WcsParams::from_header_cards(cards).unwrap();

    let scamp = header("TAN", pv);
    assert!(matches!(
        CelestialWcs::from_header_cards(&scamp),
        Err(Error::Library(_))
    ));
    let mut params = read(&scamp);
    params.set_ctype(&["RA---TPV", "DEC--TPV"]).unwrap();
    assert_eq!(sky(params), sky(read(&header("TPV", pv))));

    let both = header("TAN-SIP", &format!("{sip}{pv}"));
    assert!(CelestialWcs::from_header_cards(&both).is_err());
    let mut params = read(&both);
    params.set_pv(&[]).unwrap();
    assert_eq!(sky(params), sky(read(&header("TAN-SIP", sip))));
}

#[test]
fn builder_sets_every_keyword_and_keeps_the_first_error() {
    let pv = PvCard {
        fits_axis: 2,
        index: 1,
        value: 45.0,
    };
    let ps = PsCard {
        fits_axis: 1,
        index: 0,
        value: "text".to_owned(),
    };
    let params = Wcs::builder(2)
        .ctype(vec!["RA---COP".to_owned(), "DEC--COP".to_owned()])
        .cunit(["deg", "deg"])
        .pc([1.0, 0.0, 0.0, 2.0])
        .lonpole(170.0)
        .latpole(80.0)
        .pv([pv])
        .ps([ps.clone()])
        .radesys("FK5")
        .equinox(2000.0)
        .restfrq(1.4e9)
        .restwav(0.21)
        .specsys("LSRK")
        .alternate('B')
        .wcsname("sky");
    let set: WcsParams = params.clone().into_params().unwrap();
    assert_eq!(set.ctype(), ["RA---COP", "DEC--COP"]);
    assert_eq!(set.cunit(), ["deg", "deg"]);
    assert_eq!(set.pc(), [1.0, 0.0, 0.0, 2.0]);
    assert_eq!([set.lonpole(), set.equinox()], [Some(170.0), Some(2000.0)]);
    assert_eq!([set.restfrq(), set.restwav()], [Some(1.4e9), Some(0.21)]);
    assert_eq!(set.latpole(), 80.0);
    assert_eq!((set.pv(), set.ps()), (vec![pv], vec![ps]));
    assert_eq!(
        [set.radesys(), set.specsys(), set.wcsname()],
        ["FK5", "LSRK", "sky"]
    );
    assert_eq!(char::from(set.alternate()), 'B');

    let set = params.clone().cd([1.0, 0.0, 0.0, 1.0]).into_params();
    assert_eq!(set.unwrap().cd(), Some(&[1.0, 0.0, 0.0, 1.0][..]));
    let set = params.clone().crota([0.0, 30.0]).into_params();
    assert_eq!(set.unwrap().crota(), Some(&[0.0, 30.0][..]));

    let error = params.crval([1.0]).alternate('b').build().unwrap_err();
    assert_eq!(
        error,
        Error::InvalidArgument {
            what: "crval",
            reason: "needs one value per axis"
        }
    );
    assert!(matches!(
        Wcs::builder(0).crval([1.0]).build(),
        Err(Error::InvalidArgument { .. })
    ));
}

#[test]
fn builder_errors_name_the_keyword() {
    let (nan, infinite) = ([1.0, f64::NAN], [f64::INFINITY, 1.0]);
    let pv = |axis, index, value| PvCard {
        fits_axis: axis,
        index,
        value,
    };
    let ps = |axis, index, value: &str| PsCard {
        fits_axis: axis,
        index,
        value: value.to_owned(),
    };
    let long = "x".repeat(69);
    let new = || Wcs::builder(2);
    for (keyword, builder) in [
        ("crpix", new().crpix(nan)),
        ("crval", new().crval(nan)),
        ("cdelt", new().cdelt(infinite)),
        ("pc", new().pc([1.0; 2])),
        ("pc", new().pc([nan, nan].as_flattened())),
        ("cd", new().cd([nan, nan].as_flattened())),
        ("crota", new().crota(nan)),
        ("lonpole", new().lonpole(f64::NAN)),
        ("latpole", new().latpole(f64::NAN)),
        ("equinox", new().equinox(f64::NEG_INFINITY)),
        ("restfrq", new().restfrq(f64::NAN)),
        ("restwav", new().restwav(f64::NAN)),
        ("ctype", new().ctype(["RA", &long])),
        ("cunit", new().cunit(["deg", "\u{b0}"])),
        ("radesys", new().radesys("\n")),
        ("specsys", new().specsys(&long)),
        ("wcsname", new().wcsname(&long)),
        ("pv", new().pv([pv(3, 1, 0.0)])),
        ("pv", new().pv([pv(2, 100, 0.0)])),
        ("pv", new().pv([pv(2, 1, f64::NAN)])),
        (
            "pv",
            new().pv([pv(2, 1, 0.0), pv(1, 1, 0.0), pv(2, 1, 1.0)]),
        ),
        ("ps", new().ps([ps(0, 1, "a")])),
        ("ps", new().ps([ps(1, 100, "a")])),
        ("ps", new().ps([ps(1, 1, &long)])),
        ("ps", new().ps([ps(1, 1, "a"), ps(1, 1, "b")])),
    ] {
        let Err(Error::InvalidArgument { what, .. }) = builder.build() else {
            panic!("{keyword} must be refused");
        };
        assert_eq!(what, keyword);
    }
}

#[test]
fn library_is_the_bundled_one_with_this_feature() {
    // Without it, another crate can still turn on the feature of wcslib-src.
    if cfg!(feature = "bundled") {
        assert!(library().bundled);
    }
}

#[test]
fn display_aligns_the_values_of_the_axes() {
    let wcs = Wcs::builder(3)
        .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
        .cunit(["deg", "deg", "GHz"])
        .crpix([1.0, 1.0, 64.5])
        .crval([83.5, -22.0, 1.5])
        .cdelt([-0.5, 0.5, 0.001])
        .build()
        .unwrap();
    assert_eq!(
        wcs.to_string(),
        "\
Axis 1: CTYPE 'RA---TAN' CUNIT 'deg' CRPIX 1.0  CRVAL 83.5         CDELT -0.5
Axis 2: CTYPE 'DEC--TAN' CUNIT 'deg' CRPIX 1.0  CRVAL -22.0        CDELT 0.5
Axis 3: CTYPE 'FREQ'     CUNIT 'Hz'  CRPIX 64.5 CRVAL 1500000000.0 CDELT 1000000.0"
    );

    let text = Wcs::builder(10)
        .crval([1e-300; 10])
        .build()
        .unwrap()
        .to_string();
    let lines: Vec<&str> = text.lines().collect();
    let [first, last] = [lines[0], lines[9]].map(|line| line.find("CTYPE"));
    assert_eq!(first, last);
    assert!(lines[0].starts_with("Axis 1:  CTYPE"));
    assert!(lines[0].ends_with("CRVAL 1e-300 CDELT 1.0"));
}

#[test]
fn display_shows_the_matrix_in_use() -> Result<(), Error> {
    // When both matrices are present, PC and CDELT take precedence over CD.
    let header = "CTYPE1  = 'LINEAR'\nCDELT1  = 2.0\nPC1_1   = 3.0\nCD1_1   = 5.0";
    let wcs = Wcs::from_header_cards(&cards(header))?;
    assert_eq!(wcs.pixel_to_world_one([1.0], FITS)?, [6.0]);
    assert!(wcs.to_string().ends_with(" CDELT 2.0 PC 3.0"));
    Ok(())
}

#[test]
fn display_shows_the_matrix_and_a_distortion() {
    let header = "CTYPE1  = 'RA---TAN-SIP'\nCTYPE2  = 'DEC--TAN-SIP'\n\
                  CD1_1   = -0.01\nCD1_2   = 0.002\nCD2_2   = 0.01\n\
                  A_ORDER = 2\nB_ORDER = 2\nB_0_2   = 1.0E-4";
    assert_eq!(
        CelestialWcs::from_header_cards(&cards(header))
            .unwrap()
            .to_string(),
        "\
Axis 1: CTYPE 'RA---TAN-SIP' CUNIT 'deg' CRPIX 0.0 CRVAL 0.0 CD -0.01 0.002
Axis 2: CTYPE 'DEC--TAN-SIP' CUNIT 'deg' CRPIX 0.0 CRVAL 0.0 CD 0.0   0.01
with distortion"
    );
    let rotated = Wcs::builder(2).cdelt([2.0, 2.0]).pc([0.0, -1.0, 1.0, 0.0]);
    assert_eq!(
        rotated.build().unwrap().to_string(),
        "\
Axis 1: CTYPE '' CUNIT '' CRPIX 0.0 CRVAL 0.0 CDELT 2.0 PC 0.0 -1.0
Axis 2: CTYPE '' CUNIT '' CRPIX 0.0 CRVAL 0.0 CDELT 2.0 PC 1.0 0.0"
    );
}

/// The types that own a C struct show its values, not an address.
#[test]
fn debug_output_has_the_values() {
    let header = "CTYPE1  = 'RA---TPV'\nCTYPE2  = 'DEC--TPV'\nCRVAL1  = 83.25\nPV1_4   = 0.125";
    let wcs = Wcs::from_header_cards(&cards(header)).unwrap();
    let linear = wcs.to_linear().unwrap();
    let table = Tabular::new(&[TableAxis::new(2)], &[1.5, 2.5]).unwrap();
    let axis = Spectral::new("WAVE-F2W".parse().unwrap(), 0.25, RestValue::None).unwrap();
    for (text, value) in [
        (format!("{wcs:?}"), "crval: [83.25, 0.0]"),
        (format!("{linear:?}"), "0.125"),
        (
            format!("{:?}", wcs.to_celestial()),
            "reference: [83.25, 0.0]",
        ),
        (format!("{:?}", wcs.to_projection()), "code: Tan"),
        (format!("{table:?}"), "coords: [1.5, 2.5]"),
        (
            format!("{axis:?}"),
            "spectral_type: \"WAVE-F2W\", crval: 0.25",
        ),
    ] {
        assert!(text.contains(value), "{value} in {text}");
    }
}
