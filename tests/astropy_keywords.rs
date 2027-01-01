//! Opt-in comparison of all keywords with Astropy's `Wcsprm`:
//!
//! ```sh
//! uv run --locked cargo test --locked --test astropy_keywords -- --ignored
//! ```
//!
//! Astropy calls WCSLIB too, so this checks the wrapper.
#![cfg(not(target_family = "wasm"))]

mod common;
#[path = "common/pih.rs"]
mod pih;

use std::collections::BTreeMap;
use std::env;
use std::io::Write;
use std::process::{Command, Stdio};

use pih::pih_cards;
use wcslib_rust::celestial::LatpoleUse;
use wcslib_rust::header::{ParseOptions, WcsHeader};
use wcslib_rust::keywords::MatrixForm;
use wcslib_rust::{Wcs, WcsParams};

/// Attribute name to printed value, as in `keywords.py`.
type Values = BTreeMap<String, String>;

#[test]
#[ignore = "requires local Astropy"]
fn all_attributes_agree_with_astropy() {
    let cards = pih_cards();
    let reference = reference(cards.as_flattened(), &["-", "A", "I"]);
    let mut lines = reference.lines();
    println!("{}", lines.next().unwrap());
    let mut expected: BTreeMap<&str, Values> = BTreeMap::new();
    for line in lines {
        let (name, value) = line.split_once('=').unwrap();
        let (group, name) = name.rsplit_once(' ').unwrap();
        let values = expected.entry(group).or_default();
        assert!(values.insert(name.into(), value.into()).is_none(), "{line}");
    }

    let mut compared = 0;
    for (name, key) in [("-", ' '), ("A", 'A'), ("I", 'I')] {
        let params = WcsHeader::parse_cards(&cards, &ParseOptions::default())
            .unwrap()
            .params(key)
            .unwrap();
        let given = keyword_values(&params);
        let wcs = params.into_wcs().unwrap();
        let mut set = keyword_values(&wcs);
        add_derived_values(&mut set, &wcs);
        for (stage, actual) in [("given", given), ("set", set)] {
            let expected = &expected[format!("{name} {stage}").as_str()];
            compared += actual.len();
            for name in expected.keys().chain(actual.keys()) {
                assert_eq!(
                    actual.get(name),
                    expected.get(name),
                    "{key:?} {stage} {name}"
                );
            }
        }
    }
    println!("{compared} attribute values agree");
}

fn reference(header: &[u8], arguments: &[&str]) -> String {
    let python = env::var_os("ASTROPY_PYTHON").unwrap_or_else(|| "python".into());
    let mut child = Command::new(python)
        .arg(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/astropy/keywords.py"
        ))
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("run keywords.py with local Astropy");
    child.stdin.take().unwrap().write_all(header).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "keywords.py failed");
    String::from_utf8(output.stdout).unwrap()
}

trait Text {
    fn text(&self) -> String;
}

impl Text for f64 {
    fn text(&self) -> String {
        format!("{:016x}", self.to_bits())
    }
}

impl Text for Option<f64> {
    fn text(&self) -> String {
        self.map_or("none".into(), |value| value.text())
    }
}

impl Text for i32 {
    fn text(&self) -> String {
        self.to_string()
    }
}

impl Text for bool {
    fn text(&self) -> String {
        i32::from(*self).to_string()
    }
}

impl Text for &str {
    fn text(&self) -> String {
        (*self).into()
    }
}

impl Text for String {
    fn text(&self) -> String {
        self.clone()
    }
}

impl<T: Text> Text for [T] {
    fn text(&self) -> String {
        self.iter().map(Text::text).collect::<Vec<_>>().join("|")
    }
}

/// Insert the named fields of a struct under their own names.
macro_rules! insert_fields {
    ($values:ident, $prefix:literal, $group:expr, $($field:ident)*) => {
        $($values.insert(concat!($prefix, stringify!($field)).into(), $group.$field.text());)*
    };
}

fn keyword_values(params: &WcsParams) -> Values {
    let mut values = Values::new();
    let mut add = |name: &str, value: String| {
        values.insert(name.into(), value);
    };
    add("naxis", (params.naxis() as i32).text());
    add("alt", char::from(params.alternate()).to_string());
    add("crpix", params.crpix().text());
    add("cdelt", params.cdelt().text());
    add("crval", params.crval().text());
    add("cunit", params.cunit().text());
    add("ctype", params.ctype().text());
    if params.matrix_form() == MatrixForm::Pc {
        add("pc", params.pc().text());
    }
    if let Some(cd) = params.cd() {
        add("cd", cd.text());
    }
    if let Some(crota) = params.crota() {
        add("crota", crota.text());
    }
    add("lonpole", params.lonpole().text());
    add("latpole", params.latpole().text());
    add("restfrq", params.restfrq().unwrap_or(0.0).text());
    add("restwav", params.restwav().unwrap_or(0.0).text());
    add("velref", params.velref().unwrap_or(0).text());
    add("name", params.wcsname().text());
    add("radesys", params.radesys().text());
    add("equinox", params.equinox().text());
    add("specsys", params.specsys().text());

    let number = |column: Option<usize>| column.unwrap_or(0) as i32;
    let columns: Vec<_> = params
        .pixel_list_columns()
        .into_iter()
        .map(number)
        .collect();
    add("colnum", number(params.image_array_column()).text());
    add("colax", columns.text());
    add("cname", params.cname().text());
    add("crder", params.crder().text());
    add("csyer", params.csyer().text());
    add("czphs", params.czphs().text());
    add("cperi", params.cperi().text());

    let time = params.time_keywords();
    add("mjdref", [time.mjdrefi, time.mjdreff].text());
    insert_fields!(values, "", time,
        timesys trefpos trefdir plephem timeunit dateref timeoffs dateobs datebeg dateavg dateend
        mjdobs mjdbeg mjdavg mjdend jepoch bepoch tstart tstop xposure telapse timsyer timrder
        timedel timepixr);
    let observer = params.observer_keywords();
    let position = [
        observer.obsgeo_x,
        observer.obsgeo_y,
        observer.obsgeo_z,
        observer.obsgeo_l,
        observer.obsgeo_b,
        observer.obsgeo_h,
    ];
    values.insert("obsgeo".into(), position.text());
    insert_fields!(values, "", observer, obsorbit);
    insert_fields!(values, "", params.spectral_frame_keywords(),
        ssysobs velosys zsource ssyssrc velangl);
    insert_fields!(values, "aux.", params.aux_keywords(),
        rsun_ref dsun_obs crln_obs hgln_obs hglt_obs a_radius b_radius c_radius blon_obs blat_obs
        bdis_obs);
    values
}

/// Add what WCSLIB derives for a WCS with celestial axes.
fn add_derived_values(values: &mut Values, wcs: &Wcs) {
    let mut add = |name: &str, value: String| {
        values.insert(name.into(), value);
    };
    let index = |axis: Option<usize>| axis.map_or(-1, |axis| axis as i32).text();
    add("lng", index(wcs.longitude_axis()));
    add("lat", index(wcs.latitude_axis()));
    add("spec", index(wcs.spectral_axis()));
    add("cubeface", index(wcs.cubeface_axis()));
    add(
        "axis_types",
        wcs.axes()
            .iter()
            .map(|axis| axis.code)
            .collect::<Vec<_>>()
            .text(),
    );
    add("lngtyp", wcs.longitude_name().unwrap().text());
    add("lattyp", wcs.latitude_name().unwrap().text());

    let linear = wcs.to_linear().unwrap();
    if !linear.is_unity() {
        add("piximg_matrix", linear.matrix().text());
        add("imgpix_matrix", linear.inverse_matrix().text());
    }

    let celestial = wcs.to_celestial().unwrap().unwrap();
    let [phi0, theta0] = celestial.fiducial_point();
    let [longitude, latitude] = celestial.reference();
    let poles = [
        longitude,
        latitude,
        celestial.lonpole(),
        celestial.latpole(),
    ];
    let latpreq = match celestial.latpole_use() {
        LatpoleUse::NotRequired => 0,
        LatpoleUse::Disambiguation => 1,
        LatpoleUse::Specification => 2,
    };
    let euler = celestial.euler_angles();
    let euler = [
        euler.native_pole_longitude(),
        euler.native_pole_colatitude(),
        euler.celestial_pole_longitude(),
    ];
    for prefix in ["", "cel."] {
        add(&format!("{prefix}phi0"), phi0.text());
        add(&format!("{prefix}theta0"), theta0.text());
    }
    add("cel_offset", celestial.has_offset().text());
    add("cel.offset", celestial.has_offset().text());
    add("cel.ref", poles.text());
    add("cel.euler", euler.text());
    add("cel.latpreq", latpreq.text());
    add("cel.isolat", celestial.preserves_latitude().text());

    let projection = wcs.to_projection().unwrap().unwrap();
    let parameters: Vec<_> = projection
        .parameter_range()
        .map(|m| projection.parameter(m))
        .collect();
    let [phi0, theta0] = projection.fiducial_point();
    let [x0, y0] = projection.offset();
    add("prj.code", projection.code().to_string());
    add("prj.name", projection.name().text());
    add("prj.pv", parameters.text());
    add("prj.r0", projection.r0().text());
    add("prj.phi0", phi0.text());
    add("prj.theta0", theta0.text());
    add("prj.x0", x0.text());
    add("prj.y0", y0.text());
    add("prj.simplezen", projection.is_simple_zenithal().text());
    add("prj.equiareal", projection.is_equiareal().text());
    add("prj.conformal", projection.is_conformal().text());
    add("prj.global_projection", projection.is_global().text());
    add("prj.divergent", projection.is_divergent().text());
}
