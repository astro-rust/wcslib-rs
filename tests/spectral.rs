//! Spectral variables and axes, with the arithmetic of WCSLIB's test programs
//! `tspx.c`, `tspc.c`, `tspctrne.c`, `tspcspxe.c` and `tspcaips.c`.

mod common;

use wcslib_rust::error::{CoordinateError, ErrorKind};
use wcslib_rust::spectral::{
    GrismParameters, RestValue, Spectral, SpectralAlgorithm, SpectralAxis, SpectralType,
    SpectralVariable, SpectralVariables, convert, convert_into, translate_aips,
};
use wcslib_rust::{Coordinates, Error, Status};

use SpectralVariable::{
    AirWavelength, AngularFrequency, Beta, Energy, Frequency, OpticalVelocity, RadioVelocity,
    Redshift, VacuumWavelength, Velocity, WaveNumber,
};

const C: f64 = 299_792_458.0;
/// Rest frequency of the 21 cm line in Hz, as in WCSLIB's tests.
const HI: f64 = 1420.40595e6;

#[track_caller]
fn assert_close(actual: f64, expected: f64, relative: f64) {
    assert!(
        (actual - expected).abs() <= relative * expected.abs(),
        "{actual:e} is not {expected:e} within {relative:e}"
    );
}

fn one(from: SpectralVariable, to: SpectralVariable, rest: RestValue, value: f64) -> f64 {
    let result = convert(from, to, rest, &[value]).unwrap();
    assert_eq!(common::bits(result.status()), [0], "{from} to {to}");
    result.values()[0]
}

fn library_error<T: std::fmt::Debug>(result: Result<T, Error>) -> wcslib_rust::error::LibraryError {
    match result {
        Err(Error::Library(error)) => error,
        other => panic!("expected a library error, got {other:?}"),
    }
}

/// Convert there and back and check the relative residual, as `closure()` in
/// `tspx.c`. Returns the converted values.
fn closure(from: SpectralVariable, to: SpectralVariable, values: &[f64]) -> Vec<f64> {
    let tolerance = 1.0e-9;
    let rest = RestValue::Frequency(HI);
    let there = convert(from, to, rest, values).unwrap();
    let back = convert(to, from, rest, there.values()).unwrap();
    assert!(there.all_valid() && back.all_valid(), "{from} to {to}");
    for (&value, &back) in values.iter().zip(back.values()) {
        let scale = if value == 0.0 { 1.0 } else { value };
        assert!(
            ((back - value) / scale).abs() <= tolerance,
            "{from} to {to}: {value:e} {back:e}"
        );
    }
    there.into_values()
}

#[test]
fn converters_close() {
    let count = 9991;
    let step = C / f64::from(count);
    let velocity: Vec<f64> = (0..count)
        .map(|j| f64::from(2 * j - count + 1) * step)
        .collect();
    let rest = RestValue::Frequency(HI);
    let frequency = convert(Velocity, Frequency, rest, &velocity)
        .unwrap()
        .into_values();

    for to in [AngularFrequency, Energy, WaveNumber, RadioVelocity] {
        let values = closure(Frequency, to, &frequency);
        closure(to, Frequency, &values);
    }
    let wavelength = closure(Frequency, VacuumWavelength, &frequency);
    closure(VacuumWavelength, Frequency, &wavelength);
    let air = closure(Frequency, AirWavelength, &frequency);
    closure(AirWavelength, Frequency, &air);
    let velocity = closure(Frequency, Velocity, &frequency);
    closure(Velocity, Frequency, &velocity);
    for to in [OpticalVelocity, Redshift, AirWavelength, Velocity] {
        let values = closure(VacuumWavelength, to, &wavelength);
        closure(to, VacuumWavelength, &values);
    }
    let values = closure(AirWavelength, Velocity, &air);
    closure(Velocity, AirWavelength, &values);
    let values = closure(Velocity, Beta, &velocity);
    closure(Beta, Velocity, &values);
}

#[test]
fn hydrogen_line() {
    let line = 1.42040575e9;
    let wavelength = one(Frequency, VacuumWavelength, RestValue::None, line);
    assert_close(wavelength, 0.21106114, 1e-7);
    assert_close(
        one(Frequency, WaveNumber, RestValue::None, line),
        1.0 / wavelength,
        1e-15,
    );
    assert_close(
        one(Frequency, AngularFrequency, RestValue::None, line),
        std::f64::consts::TAU * line,
        1e-15,
    );
    // h nu = 5.87433 micro eV
    let electronvolt = 1.602176634e-19;
    assert_close(
        one(Frequency, Energy, RestValue::None, line) / electronvolt,
        5.87433e-6,
        2e-6,
    );

    // The line shifted to 1.4 GHz. The rest value can have either form.
    let shifted = 1.4e9;
    let ratio = line / shifted;
    for rest in [RestValue::Frequency(line), RestValue::Wavelength(C / line)] {
        let expected = [
            (RadioVelocity, C * (1.0 - 1.0 / ratio)),
            (OpticalVelocity, C * (ratio - 1.0)),
            (Redshift, ratio - 1.0),
            (Velocity, C * (ratio * ratio - 1.0) / (ratio * ratio + 1.0)),
            (Beta, (ratio * ratio - 1.0) / (ratio * ratio + 1.0)),
        ];
        for (variable, expected) in expected {
            assert_close(one(Frequency, variable, rest, shifted), expected, 1e-13);
        }
    }
    // No rest value is needed between velocities.
    assert_close(
        one(Redshift, RadioVelocity, RestValue::None, 1.0),
        C / 2.0,
        1e-15,
    );
}

#[test]
fn air_wavelength() {
    // n(500 nm) = 1.000279 in the dispersion formula of the IAU standard,
    // with the wave number in air in 1/m.
    let air = one(VacuumWavelength, AirWavelength, RestValue::None, 500e-9);
    let s = air.powi(-2);
    let n = 1.0 + 6.4328e-5 + 2.94981e10 / (1.46e14 - s) + 2.554e8 / (0.41e14 - s);
    assert_close(500e-9 / air, n, 1e-12);
    assert_close(air, 499.8605e-9, 1e-6);
}

#[test]
fn every_pair_agrees_with_all_variables_at_once() {
    let rest = RestValue::Frequency(HI);
    let point = SpectralVariables::new(Velocity, 4.3e5, rest).unwrap();
    assert_close(point.rest_wavelength().unwrap(), C / HI, 1e-15);
    assert_eq!(point.rest_frequency(), Some(HI));
    let mut derivatives = 0;
    for &from in SpectralVariable::ALL {
        for &to in SpectralVariable::ALL {
            let value = point.get(from).unwrap();
            assert_close(one(from, to, rest, value), point.get(to).unwrap(), 1e-11);
            // Derivatives against central differences
            if let Some(derivative) = point.derivative(to, from) {
                derivatives += 1;
                let step = 1e-3 * value;
                let difference =
                    one(from, to, rest, value + step) - one(from, to, rest, value - step);
                assert_close(difference / (2.0 * step), derivative, 1e-5);
            }
        }
    }
    assert_eq!(derivatives, 26);
}

#[test]
fn derivatives_are_finite() {
    // 1 TeV relative to the 21 cm line: the velocity rounds to -c.
    let energy = 1.602176634e-7;
    let point = SpectralVariables::new(Energy, energy, RestValue::Frequency(HI)).unwrap();
    assert_eq!(point.derivative(Frequency, Velocity), None);
    assert!(point.derivative(Frequency, VacuumWavelength).is_some());
}

#[test]
fn missing_rest_values() {
    let waves = SpectralVariables::new(Frequency, HI, RestValue::None).unwrap();
    assert_eq!(
        (waves.rest_frequency(), waves.rest_wavelength()),
        (None, None)
    );
    assert_close(waves.get(VacuumWavelength).unwrap(), C / HI, 1e-15);
    assert_eq!(waves.get(Redshift), None);
    assert_eq!(waves.derivative(Frequency, Velocity), None);
    let velocities = SpectralVariables::new(Redshift, 1.0, RestValue::None).unwrap();
    assert_close(velocities.get(OpticalVelocity).unwrap(), C, 1e-15);
    assert_eq!(velocities.get(Frequency), None);

    let converted = convert(Frequency, Redshift, RestValue::None, &[HI]);
    assert!(matches!(converted, Err(Error::InvalidArgument { .. })));
    let axis = Spectral::new("ZOPT-F2W".parse().unwrap(), 0.1, RestValue::None);
    let error = library_error(axis);
    assert_eq!(error.function, "spcset");
    assert_eq!(error.kind, ErrorKind::InvalidParameter);
    assert_eq!(
        error.message,
        "Missing required rest frequency or wavelength"
    );
}

/// WCSLIB takes the frequency of a header that has both keywords.
#[test]
fn rest_value_of_a_header() {
    for (restfrq, restwav, expected) in [
        (Some(HI), Some(0.2), RestValue::Frequency(HI)),
        (None, Some(0.2), RestValue::Wavelength(0.2)),
        (None, None, RestValue::None),
    ] {
        assert_eq!(RestValue::from_keywords(restfrq, restwav), expected);
    }
}

/// Invalid elements of a batch do not affect the others.
fn check_batch(to: SpectralVariable, rest: RestValue, input: &[f64; 4]) {
    let batch = convert(Frequency, to, rest, input).unwrap();
    // A frequency of zero has an angular frequency.
    let zero = u32::from(to != AngularFrequency);
    assert_eq!(common::bits(batch.status()), [0, zero, 1, 0], "{to}");
    assert_eq!(batch.values()[0], one(Frequency, to, rest, input[0]));
    assert_eq!(batch.values()[3], one(Frequency, to, rest, input[3]));
    assert!(batch.values()[2].is_nan());
}

#[test]
fn invalid_elements_of_a_conversion() {
    let rest = RestValue::Frequency(HI);
    let input = [HI, 0.0, f64::NAN, 2.0 * HI];
    for to in [VacuumWavelength, OpticalVelocity, AngularFrequency] {
        check_batch(to, rest, &input);
    }

    check_batch(AirWavelength, rest, &input);

    // Infinite input is invalid although 1 / inf is finite.
    let infinite = convert(Frequency, VacuumWavelength, rest, &[f64::INFINITY]).unwrap();
    assert_eq!(common::bits(infinite.status()), [1]);

    // An invalid element far into a long batch
    let mut long = vec![HI; 3000];
    long[2500] = 0.0;
    let batch = convert(Frequency, VacuumWavelength, rest, &long).unwrap();
    assert_eq!(common::bits(batch.status()).iter().sum::<u32>(), 1);
    assert_eq!(batch.status()[2500].bits(), 1);
    assert!(batch.values()[2500].is_nan());
    assert_close(batch.values()[2999], C / HI, 1e-15);

    for value in [0.0, -HI, f64::NAN, f64::INFINITY] {
        let rest = RestValue::Frequency(value);
        let result = convert(Frequency, Redshift, rest, &[HI]);
        assert!(
            matches!(result, Err(Error::InvalidArgument { .. })),
            "{value}"
        );
    }

    // After an error, the slices of the caller hold no results.
    let (mut output, mut status) = ([1.0; 2], [Status::VALID; 2]);
    let none = RestValue::None;
    assert!(
        convert_into(
            Frequency,
            Redshift,
            none,
            &[HI; 2],
            &mut output,
            &mut status
        )
        .is_err()
    );
    assert!(output.iter().all(|value| value.is_nan()));
    assert_eq!(common::bits(&status), [1, 1]);

    // Faster than light: a valid number without a frequency.
    assert_eq!(
        SpectralVariables::new(Velocity, 2.0 * C, rest).unwrap_err(),
        Error::InvalidArgument {
            what: "value",
            reason: "has no finite counterpart in other variables"
        }
    );

    let error = library_error(SpectralVariables::new(Frequency, 0.0, rest));
    assert_eq!(error.kind, ErrorKind::InvalidSpectral);
    assert_eq!(error.message, "Invalid spectral variable: frequency == 0");
}

/// The square root in the relativistic formulas is not real above c. WCSLIB
/// says so with a status, see `spx.h`.
#[test]
fn a_velocity_beyond_that_of_light_is_rejected() {
    let rest = RestValue::Frequency(HI);
    let check = |result: &Coordinates, expected: f64| {
        assert!(matches!(
            result.status()[0].error(),
            Some(CoordinateError::InvalidCoordinate { .. })
        ));
        assert!(result.values()[0].is_nan() && result.status()[1].is_valid());
        assert_close(result.values()[1], expected, 1e-14);
    };
    // At 0.6 c the wavelength doubles.
    let velocity = [2.0 * C, 0.6 * C];
    for (to, expected) in [(Frequency, HI / 2.0), (VacuumWavelength, 2.0 * C / HI)] {
        check(&convert(Velocity, to, rest, &velocity).unwrap(), expected);
    }

    // An axis that is linear in the velocity, with redshift 0 at velocity 0.
    let ctype: SpectralType = "ZOPT-V2W".parse().unwrap();
    let reference = ctype.reference_from_linear(0.0, rest).unwrap();
    let axis = Spectral::new(ctype, reference.value, rest).unwrap();
    let x = velocity.map(|velocity| velocity * reference.derivative);
    check(&axis.intermediate_to_world(&x).unwrap(), 1.0);
}

/// A linear axis in the basic variable of a `tspc.c` section.
struct Grid {
    count: u32,
    crpix: f64,
    crval: f64,
    cdelt: f64,
}

impl Grid {
    fn span(first: f64, last: f64) -> Self {
        let (count, crpix) = (10_001, 5001.0);
        let cdelt = (last - first) / f64::from(count - 1);
        Self {
            count,
            crpix,
            crval: first + (crpix - 1.0) * cdelt,
            cdelt,
        }
    }

    /// Closure of the axis in pixels, with the tolerance of `tspc.c`.
    fn check(&self, ctype: &str, rest: RestValue, grism: Option<GrismParameters>) {
        let tolerance = 1.0e-11;
        let ctype: SpectralType = ctype.parse().unwrap();
        let reference = ctype.reference_from_linear(self.crval, rest).unwrap();
        let cdelt = self.cdelt * reference.derivative;
        let axis = match grism {
            None => Spectral::new(ctype.clone(), reference.value, rest),
            Some(grism) => Spectral::with_grism(ctype.clone(), reference.value, rest, grism),
        }
        .unwrap();
        assert_eq!(axis.spectral_type(), &ctype);
        assert_eq!((axis.crval(), axis.rest()), (reference.value, rest));
        assert_eq!(axis.grism(), grism.as_ref());

        let x: Vec<f64> = (1..=self.count)
            .map(|pixel| (f64::from(pixel) - self.crpix) * cdelt)
            .collect();
        let world = axis.intermediate_to_world(&x).unwrap();
        let back = axis.clone().world_to_intermediate(world.values()).unwrap();
        assert!(world.all_valid() && back.all_valid(), "{ctype}");
        let residual = x
            .iter()
            .zip(back.values())
            .map(|(x, back)| ((back - x) / cdelt).abs())
            .fold(0.0, f64::max);
        assert!(residual <= tolerance, "{ctype}: {residual:e} pixels");

        // Beyond tspc.c: the axis is linear in the basic variable of its type.
        if grism.is_none() {
            let linear = ctype.linear_in().unwrap();
            let values = convert(ctype.variable(), linear, rest, world.values()).unwrap();
            for (pixel, value) in (1..=self.count).zip(values.values()) {
                let expected = self.crval + (f64::from(pixel) - self.crpix) * self.cdelt;
                let error = (value - expected) / self.crval.abs().max(self.cdelt.abs() * 5e3);
                assert!(error.abs() < 1e-12, "{ctype} pixel {pixel}: {error:e}");
            }
        }
    }
}

#[test]
fn axes_close() {
    let frequency = |value| RestValue::Frequency(value);
    let wavelength = |value| RestValue::Wavelength(value);
    let none = RestValue::None;

    let grid = Grid::span(1.0e9, 2.0e9);
    grid.check("WAVE-F2W", none, None);
    grid.check("VOPT-F2W", wavelength(C / HI), None);
    grid.check("ZOPT-F2W", wavelength(C / HI), None);
    grid.check("AWAV-F2A", none, None);
    grid.check("VELO-F2V", frequency(HI), None);
    grid.check("BETA-F2V", frequency(HI), None);

    let line = 700.0e-9;
    let grid = Grid::span(300.0e-9, 900.0e-9);
    for ctype in ["FREQ-W2F", "AFRQ-W2F", "ENER-W2F", "WAVN-W2F", "AWAV-W2A"] {
        grid.check(ctype, none, None);
    }
    grid.check("VRAD-W2F", frequency(C / line), None);
    grid.check("VELO-W2V", wavelength(line), None);
    grid.check("BETA-W2V", wavelength(line), None);

    for ctype in ["FREQ-A2F", "AFRQ-A2F", "ENER-A2F", "WAVN-A2F", "WAVE-A2W"] {
        grid.check(ctype, none, None);
    }
    grid.check("VRAD-A2F", frequency(C / line), None);
    for ctype in ["VOPT-A2W", "ZOPT-A2W", "VELO-A2V", "BETA-A2V"] {
        grid.check(ctype, wavelength(line), None);
    }

    let grid = Grid::span(-0.96 * C, 0.96 * C);
    for ctype in ["FREQ-V2F", "AFRQ-V2F", "ENER-V2F", "WAVN-V2F", "VRAD-V2F"] {
        grid.check(ctype, frequency(HI), None);
    }
    for ctype in ["WAVE-V2W", "VOPT-V2W", "ZOPT-V2W", "AWAV-V2A"] {
        grid.check(ctype, wavelength(C / HI), None);
    }
}

#[test]
fn grism_axes_close() {
    // The KPNO MARS spectrograph
    let mars = GrismParameters {
        ruling_density: 4.5e5,
        order: 1.0,
        incidence: 27.0,
        refractive_index: 1.765,
        dispersion: -1.077e6,
        grating_tilt: 3.0,
        detector_tilt: 5.0,
    };
    let line = 650.0e-9;
    let grid = Grid::span(300.0e-9, 1000.0e-9);
    for ctype in [
        "FREQ-GRI", "AFRQ-GRI", "ENER-GRI", "WAVN-GRI", "WAVE-GRI", "AWAV-GRI",
    ] {
        grid.check(ctype, RestValue::None, Some(mars));
    }
    grid.check("VRAD-GRI", RestValue::Frequency(C / line), Some(mars));
    for ctype in ["VOPT-GRI", "ZOPT-GRI", "VELO-GRI", "BETA-GRI"] {
        grid.check(ctype, RestValue::Wavelength(line), Some(mars));
    }

    // Figure 5 of WCS Paper III
    let mars = GrismParameters {
        grating_tilt: 0.0,
        detector_tilt: 0.0,
        ..mars
    };
    let grid = Grid {
        count: 1700,
        crpix: 719.8,
        crval: 7245.2e-10,
        cdelt: 2.956e-10,
    };
    grid.check("AWAV-GRA", RestValue::None, Some(mars));
    grid.check("VELO-GRA", RestValue::Wavelength(8500.0e-10), Some(mars));

    // The grism equation of Paper III, solved for
    // the intermediate world coordinate of the wavelengths of the axis
    let reference = 7245.2e-10;
    for (grating_tilt, detector_tilt) in [(0.0, 0.0), (3.0, 5.0)] {
        let grism = GrismParameters {
            grating_tilt,
            detector_tilt,
            ..mars
        };
        let ctype = "AWAV-GRA".parse().unwrap();
        let axis = Spectral::with_grism(ctype, reference, RestValue::None, grism).unwrap();
        let x = [1.0, 719.8, 1700.0].map(|pixel| 2.956e-10 * (pixel - 719.8));
        let world = axis.intermediate_to_world(&x).unwrap();
        if grating_tilt == 0.0 {
            for (value, expected) in world.values().iter().zip([529.834, 724.520, 1023.926]) {
                assert!((value * 1e9 - expected).abs() < 1e-3);
            }
        }
        let sin_alpha = grism.incidence.to_radians().sin();
        let theta = detector_tilt.to_radians();
        let ruling = grism.ruling_density * grism.order / grating_tilt.to_radians().cos();
        let beta = |wavelength: f64| {
            let index = grism.refractive_index + grism.dispersion * (wavelength - reference);
            (ruling * wavelength - index * sin_alpha).asin()
        };
        let scale =
            beta(reference).cos() * theta.cos().powi(2) / (ruling - grism.dispersion * sin_alpha);
        for (&x, &wavelength) in x.iter().zip(world.values()) {
            let angle = beta(wavelength) - beta(reference) - theta;
            let expected = scale * (angle.tan() + theta.tan());
            assert!((x - expected).abs() < 1e-18, "{x:e} {expected:e}");
        }
    }
    // The default parameters describe no grating.
    let ctype = "AWAV-GRA".parse().unwrap();
    let none = Spectral::with_grism(
        ctype,
        reference,
        RestValue::None,
        GrismParameters::default(),
    );
    assert!(matches!(none, Err(Error::InvalidArgument { .. })));

    // Grism parameters belong to a grism type, and only to one.
    let ctype = |text: &str| text.parse::<SpectralType>().unwrap();
    for result in [
        Spectral::new(ctype("AWAV-GRA"), reference, RestValue::None),
        Spectral::with_grism(ctype("AWAV"), reference, RestValue::None, mars),
        Spectral::with_grism(ctype("AWAV-GRA"), f64::NAN, RestValue::None, mars),
    ] {
        assert!(matches!(result, Err(Error::InvalidArgument { .. })));
    }

    // A wavelength that the grating cannot diffract
    let ctype: SpectralType = "AWAV-GRA".parse().unwrap();
    let axis = Spectral::with_grism(ctype, 7245.2e-10, RestValue::None, mars).unwrap();
    let x = axis.world_to_intermediate(&[7245.2e-10, 1.0e-3]).unwrap();
    assert_eq!(common::bits(x.status()), [0, 1]);
    assert!(x.values()[0].abs() < 1e-20 && x.values()[1].is_nan());
}

#[test]
fn invalid_elements_of_an_axis() {
    // Linear in frequency with steps of 1 GHz: the second has frequency 0.
    let ctype: SpectralType = "ZOPT-F2W".parse().unwrap();
    let rest = RestValue::Frequency(1.0e9);
    let reference = ctype.reference_from_linear(1.0e9, rest).unwrap();
    let step = 1.0e9 * reference.derivative;
    let axis = Spectral::new(ctype, reference.value, rest).unwrap();
    let world = axis
        .intermediate_to_world(&[0.0, -step, step, f64::NAN])
        .unwrap();
    assert_eq!(common::bits(world.status()), [0, 1, 0, 1]);
    assert!(world.values()[0].abs() < 1e-15);
    assert_close(world.values()[2], -0.5, 1e-14);
    assert!(world.values()[1].is_nan());

    let x = axis.world_to_intermediate(&[-0.5, -1.0, 0.0]).unwrap();
    assert_eq!(common::bits(x.status()), [0, 1, 0]);
    assert_close(x.values()[0], step, 1e-14);
}

#[test]
fn spectral_types() {
    let velocity: SpectralType = "BETA-W2V".parse().unwrap();
    assert_eq!(velocity.name(), "Velocity ratio (v/c)");
    assert_eq!(velocity.unit(), "");
    for (text, unit) in [
        ("FREQ", "Hz"),
        ("WAVN-W2F", "/m"),
        ("ENER", "J"),
        ("VOPT", "m/s"),
    ] {
        assert_eq!(text.parse::<SpectralType>().unwrap().unit(), unit);
    }
    assert_eq!(velocity.linear_in(), Some(VacuumWavelength));
    assert!(velocity.requires_rest());
    // The rest value cancels out.
    let radio: SpectralType = "VRAD-V2F".parse().unwrap();
    assert!(!radio.requires_rest());

    // The parts of a type, and the type of these parts.
    for (text, variable, algorithm) in [
        ("BETA-W2V", Beta, SpectralAlgorithm::W2V),
        ("AWAV-GRA", AirWavelength, SpectralAlgorithm::GrismAir),
        ("FREQ", Frequency, SpectralAlgorithm::Linear),
    ] {
        let parsed: SpectralType = text.parse().unwrap();
        assert_eq!(
            (parsed.variable(), parsed.algorithm()),
            (variable, algorithm)
        );
        assert_eq!(SpectralType::new(variable, algorithm), Ok(parsed));
    }
    let error = library_error(SpectralType::new(Redshift, SpectralAlgorithm::W2F));
    assert_eq!(error.kind, ErrorKind::InvalidParameter);

    let normalized = |text: &str| text.parse::<SpectralType>().unwrap().to_string();
    assert_eq!(normalized("FREQ    "), "FREQ");
    assert_eq!(normalized("AWAV-GRA"), "AWAV-GRA");
    assert_eq!(normalized("FREQ-F2F"), "FREQ");
    assert_eq!(normalized("WAVE-W2W"), "WAVE");
    assert!("WAVE-F2F".parse::<SpectralType>().is_err());
    assert_eq!("VOPT".parse::<SpectralVariable>().unwrap(), OpticalVelocity);
    assert!("vopt".parse::<SpectralVariable>().is_err());
    assert_eq!(normalized("ENER-LOG"), "ENER-LOG");

    let error = library_error("ZOPT-F2V".parse::<SpectralType>());
    assert_eq!(error.function, "spctype");
    assert_eq!(error.kind, ErrorKind::InvalidParameter);
    assert_eq!(
        error.message,
        "In spectral type 'ZOPT-F2V', P- and S-type variables are inconsistent"
    );
    let error = library_error("RA--".parse::<SpectralType>());
    assert_eq!(error.message, "Unknown spectral type 'RA--    '");
    assert!("".parse::<SpectralType>().is_err());
    for text in [
        "FREQ-XYZ",
        "FREQ-F2?",
        "FREQ-F3W",
        "FREQ-GRX",
        "FREQF2W",
        "FREQ-LOG2",
    ] {
        let result = text.parse::<SpectralType>();
        assert!(
            matches!(result, Err(Error::InvalidArgument { .. })),
            "{text}"
        );
    }
}

#[test]
fn reference_values() {
    // The input of tspcspxe.c has no wavelength.
    let ctype: SpectralType = "WAVE-F2W".parse().unwrap();
    let error = library_error(ctype.reference_to_linear(0.0, RestValue::Frequency(1.420e9)));
    assert_eq!(error.function, "spcspxe");
    assert_eq!(error.status, 2);
    assert_eq!(error.message, "Invalid spectral variable: frequency == 0");
    assert!(ctype.reference_from_linear(0.0, RestValue::None).is_err());

    let frequency = ctype.reference_to_linear(0.2, RestValue::None).unwrap();
    assert_close(frequency.value, C / 0.2, 1e-15);
    assert_close(frequency.derivative, -C / 0.04, 1e-14);
    let wavelength = ctype
        .reference_from_linear(frequency.value, RestValue::None)
        .unwrap();
    assert_close(wavelength.value, 0.2, 1e-15);
    assert_close(wavelength.derivative * frequency.derivative, 1.0, 1e-14);

    let tabular: SpectralType = "WAVE-TAB".parse().unwrap();
    let error = library_error(tabular.reference_to_linear(0.2, RestValue::None));
    assert_eq!(
        error.message,
        "Can't handle logarithmic or tabular coordinates"
    );
}

#[test]
fn axis_translation() {
    // The input of tspctrne.c
    let optical = SpectralAxis {
        spectral_type: "VOPT-F2W".parse().unwrap(),
        crval: 1.0e6,
        cdelt: 1.0e3,
    };
    let radio = optical.translate(RadioVelocity, RestValue::None).unwrap();
    let ratio = 1.0 + 1.0e6 / C;
    assert_eq!(radio.spectral_type.to_string(), "VRAD");
    assert_close(radio.crval, C * (1.0 - 1.0 / ratio), 1e-12);
    assert_close(radio.cdelt, 1.0e3 / (ratio * ratio), 1e-12);

    let rest = RestValue::Frequency(HI);
    for &variable in SpectralVariable::ALL {
        let translated = optical.translate(variable, rest).unwrap();
        assert_eq!(translated.spectral_type.variable(), variable);
        assert_eq!(translated.spectral_type.linear_in(), Some(Frequency));
        let back = translated.translate(OpticalVelocity, rest).unwrap();
        assert_eq!(back.spectral_type, optical.spectral_type);
        assert_close(back.crval, optical.crval, 1e-9);
        assert_close(back.cdelt, optical.cdelt, 1e-9);
    }
    let grism = SpectralAxis {
        spectral_type: "WAVE-GRI".parse().unwrap(),
        crval: 500e-9,
        cdelt: 1e-10,
    };
    let frequency = grism.translate(Frequency, RestValue::None).unwrap();
    assert_eq!(frequency.spectral_type.to_string(), "FREQ-GRI");

    let error = library_error(optical.translate(Frequency, RestValue::None));
    assert_eq!(error.function, "spctrne");
    assert_eq!(
        error.message,
        "Missing required rest frequency or wavelength"
    );
    // The rest wavelength, with 1.4 GHz as the reference
    let frequency = SpectralAxis {
        spectral_type: "FREQ".parse().unwrap(),
        crval: 1.4e9,
        cdelt: 1.0e4,
    };
    let redshift = frequency
        .translate(Redshift, RestValue::Wavelength(0.2))
        .unwrap();
    assert_eq!(redshift.spectral_type.to_string(), "ZOPT-F2W");
    assert_close(redshift.crval, C / 1.4e9 / 0.2 - 1.0, 1e-13);
    assert_close(redshift.cdelt, -1.0e4 * C / 1.4e9 / 1.4e9 / 0.2, 1e-13);

    // A radio velocity of c is frequency 0, which has no wavelength.
    let limit = SpectralAxis {
        spectral_type: "VRAD".parse().unwrap(),
        crval: C,
        cdelt: 1.0,
    };
    assert!(limit.translate(VacuumWavelength, rest).is_err());
    let without_width = SpectralAxis {
        cdelt: 0.0,
        ..limit
    };
    let result = without_width.translate(VacuumWavelength, rest);
    assert!(matches!(result, Err(Error::InvalidArgument { .. })));
}

#[test]
fn aips_types() {
    let frames = [
        "LSRK", "BARYCENT", "TOPOCENT", "LSRD", "GEOCENTR", "SOURCE", "GALACTOC",
    ];
    // The combinations of tspcaips.c, with the rules in the manual of spcaips()
    for ctype in ["FREQ", "VELO", "FELO"] {
        for (suffix, named) in [
            ("-LSR", Some("LSRK")),
            ("-HEL", Some("BARYCENT")),
            ("-OBS", Some("TOPOCENT")),
            ("    ", None),
        ] {
            for frame in 0..=8 {
                for kind in 0..3 {
                    let velref = frame + 256 * kind;
                    let text = format!("{ctype}{suffix}");
                    let result = translate_aips(&text, velref as i32);
                    let specsys = if frame == 0 {
                        named
                    } else {
                        frames.get(frame - 1).copied()
                    };
                    let context = format!("{text} {velref}");
                    if frame == 8 && ctype != "FELO"
                        || kind == 2 && ctype == "VELO" && specsys.is_some()
                    {
                        let error = library_error(result);
                        assert_eq!(error.function, "spcaips", "{context}");
                        assert_eq!(error.kind, ErrorKind::InvalidParameter);
                        continue;
                    }
                    if frame == 8 {
                        assert!(result.is_err(), "{context}");
                        continue;
                    }
                    let expected = match (ctype, kind, specsys) {
                        ("FELO", ..) => Some("VOPT-F2W"),
                        (_, _, None) => None,
                        ("VELO", 0, _) => Some("VOPT"),
                        ("VELO", ..) => Some("VRAD"),
                        _ => Some("FREQ"),
                    };
                    let result = result.unwrap();
                    let actual = result
                        .as_ref()
                        .map(|result| result.spectral_type.to_string());
                    assert_eq!(actual.as_deref(), expected, "{context}");
                    if let Some(result) = result {
                        assert_eq!(result.specsys.as_deref(), specsys, "{context}");
                    }
                }
            }
        }
    }
}
