//! Spectral variables and spectral axes. Wraps `spx.h` and `spc.h`.
//!
//! The module follows [WCS Paper III](https://doi.org/10.1051/0004-6361:20053818).
//! It works without a FITS header and offers
//!
//! - [`convert`]: convert values between two spectral variables,
//! - [`SpectralVariables`]: one value expressed in all variables, with derivatives,
//! - [`SpectralType`]: the meaning of a `CTYPE` such as `VOPT-F2W`,
//! - [`Spectral`]: a spectral axis that transforms coordinates,
//! - [`SpectralAxis::translate`]: rewrite the keywords of an axis for another variable,
//! - [`translate_aips`]: translate `CTYPE` values of the older AIPS convention,
//! - [`Wcs::translate_spectral`]: express the spectral axis of a WCS in another variable.
//!
//! ```
//! use wcslib_rust::spectral::{RestValue, Spectral, SpectralType, SpectralVariable, convert};
//!
//! # fn main() -> Result<(), wcslib_rust::Error> {
//! // The rest wavelength of the 21 cm line
//! let line = 1.42040575e9;
//! let wavelength = convert(
//!     SpectralVariable::Frequency,
//!     SpectralVariable::VacuumWavelength,
//!     RestValue::None,
//!     &[line],
//! )?;
//! assert!((wavelength.values()[0] - 0.21106).abs() < 1e-5);
//!
//! // Optical velocities of a spectrum with channels of equal frequency width
//! let axis = Spectral::new(
//!     "VOPT-F2W".parse::<SpectralType>()?,
//!     1.0e6,
//!     RestValue::Frequency(line),
//! )?;
//! let velocity = axis.intermediate_to_world(&[0.0, 5.0e3])?;
//! assert!((velocity.values()[0] - 1.0e6).abs() < 1e-6);
//! # Ok(())
//! # }
//! ```
//!
//! # Units
//!
//! All values are in SI units: Hz, rad/s, J, 1/m, m and m/s. Redshift and
//! beta have no unit. WCSLIB uses c = 299792458 m/s and the Planck constant
//! 6.6260755e-34 J s, which exceeds the exact SI value by 8 parts in 10⁷.
//!
//! # Invalid elements
//!
//! Functions on slices return [`Coordinates`] with one element per row. The
//! value of an invalid element is NaN. An element is invalid if
//!
//! - the input is not finite,
//! - WCSLIB rejects it, such as a frequency of zero converted to a wavelength,
//! - the result is not finite, such as the frequency of a relativistic
//!   velocity above c.
//!
//! There is no check for physical meaning, as in WCSLIB. Negative frequencies
//! and wavelengths are converted like positive ones. So are values that imply
//! them: radio velocities above c, and redshifts below −1. The results have
//! a valid status but no physical meaning.
//!
//! If a function that writes into slices returns an error, all values in them
//! are NaN and every status is invalid.
//!
//! # Wavelengths in air
//!
//! WCSLIB converts a wavelength in air to vacuum with the IAU standard
//! dispersion formula (Edlén 1953, quoted by Cox 2000):
//!
//! `vacuum = n * air`, with
//! `n = 1.000064328 + 2.554e8 / (0.41e14 - s) + 294.981e8 / (1.46e14 - s)`
//! and `s = 1 / air²` in m⁻².
//!
//! The inverse solves the same formula by iteration. The published Paper III
//! has a different formula, with a ratio of about 1.000015 between the two.
//! The formula is evaluated with the wave number in air. With the one in
//! vacuum, the result at 500 nm differs by 3.7 parts in 10⁹.
//! The formula is meant for 200 nm to 10 µm. WCSLIB does not check the range.
//!
//! # Not included
//!
//! `spcsize` and `spcenq` report internal state of the C struct. `spcprt`,
//! `spcperr` and `spxperr` print what `Debug` and [`Error`] show. `spctyp`,
//! `spcspx`, `spcxps` and `spctrn` are deprecated forms of wrapped functions.

use std::alloc::{Layout, handle_alloc_error};
use std::ffi::{c_char, c_int};
use std::fmt;
use std::ptr::{self, NonNull};
use std::str::FromStr;

use crate::coordinates::{Coordinates, Status};
use crate::error::{Error, ErrorKind, LibraryError};
use crate::ffi::{self, ShimError};
use crate::wcs::Wcs;

/// Speed of light in m/s, as in WCSLIB.
const C: f64 = 299_792_458.0;

/// Elements per call into WCSLIB.
const CHUNK: usize = 1024;

/// A spectral variable, the first four characters of a spectral `CTYPE`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpectralVariable {
    /// Frequency in Hz (`FREQ`).
    Frequency,
    /// Angular frequency in rad/s (`AFRQ`), an extension of WCSLIB.
    AngularFrequency,
    /// Photon energy in J (`ENER`).
    Energy,
    /// Wave number in 1/m (`WAVN`).
    WaveNumber,
    /// Radio velocity in m/s (`VRAD`): c (ν₀ − ν) / ν₀.
    RadioVelocity,
    /// Wavelength in vacuum in m (`WAVE`).
    VacuumWavelength,
    /// Optical velocity in m/s (`VOPT`): c (λ − λ₀) / λ₀.
    OpticalVelocity,
    /// Redshift (`ZOPT`): (λ − λ₀) / λ₀.
    Redshift,
    /// Wavelength in air in m (`AWAV`).
    AirWavelength,
    /// Relativistic radial velocity in m/s (`VELO`).
    Velocity,
    /// Relativistic velocity divided by c (`BETA`).
    Beta,
}

use SpectralVariable::{
    AirWavelength, AngularFrequency, Beta, Energy, Frequency, OpticalVelocity, RadioVelocity,
    Redshift, VacuumWavelength, Velocity, WaveNumber,
};

impl SpectralVariable {
    /// All variables.
    pub const ALL: &'static [Self] = &[
        Frequency,
        AngularFrequency,
        Energy,
        WaveNumber,
        RadioVelocity,
        VacuumWavelength,
        OpticalVelocity,
        Redshift,
        AirWavelength,
        Velocity,
        Beta,
    ];

    /// The four-letter FITS code, such as `FREQ`.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Frequency => "FREQ",
            AngularFrequency => "AFRQ",
            Energy => "ENER",
            WaveNumber => "WAVN",
            RadioVelocity => "VRAD",
            VacuumWavelength => "WAVE",
            OpticalVelocity => "VOPT",
            Redshift => "ZOPT",
            AirWavelength => "AWAV",
            Velocity => "VELO",
            Beta => "BETA",
        }
    }

    /// The variable of a four-letter FITS code.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .iter()
            .copied()
            .find(|variable| variable.code() == code)
    }

    /// The basic variable that this one is a linear function of: frequency,
    /// wavelength in vacuum, wavelength in air or relativistic velocity.
    #[must_use]
    pub fn basic(self) -> Self {
        match self {
            Frequency | AngularFrequency | Energy | WaveNumber | RadioVelocity => Frequency,
            VacuumWavelength | OpticalVelocity | Redshift => VacuumWavelength,
            AirWavelength => AirWavelength,
            Velocity | Beta => Velocity,
        }
    }

    /// Whether the variable measures a velocity relative to a rest value.
    #[must_use]
    pub fn is_velocity(self) -> bool {
        matches!(
            self,
            RadioVelocity | OpticalVelocity | Redshift | Velocity | Beta
        )
    }

    fn from_basic_letter(letter: c_char) -> Option<Self> {
        match letter as u8 {
            b'F' => Some(Frequency),
            b'W' | b'w' => Some(VacuumWavelength),
            b'A' | b'a' => Some(AirWavelength),
            b'V' => Some(Velocity),
            _ => None,
        }
    }
}

/// Prints the FITS code.
impl fmt::Display for SpectralVariable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.code())
    }
}

/// Reads the four-letter FITS code.
///
/// # Errors
///
/// Returns [`Error::InvalidArgument`] for an unknown code.
impl FromStr for SpectralVariable {
    type Err = Error;

    fn from_str(code: &str) -> Result<Self, Error> {
        Self::from_code(code).ok_or(Error::invalid("code", "is not a spectral variable"))
    }
}

/// The rest frequency or rest wavelength of a spectral line.
///
/// The value must be positive and finite.
///
/// Needed for conversions between a wave variable, such as frequency or
/// wavelength, and a velocity variable, such as redshift.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum RestValue {
    /// No rest value.
    #[default]
    None,
    /// Rest frequency in Hz (`RESTFRQ`).
    Frequency(f64),
    /// Rest wavelength in vacuum in m (`RESTWAV`).
    Wavelength(f64),
}

impl RestValue {
    /// Combine the values of [`WcsParams::restfrq`](crate::WcsParams::restfrq) and
    /// [`WcsParams::restwav`](crate::WcsParams::restwav). The frequency takes
    /// precedence, as in WCSLIB.
    #[must_use]
    pub fn from_keywords(restfrq: Option<f64>, restwav: Option<f64>) -> Self {
        match (restfrq, restwav) {
            (Some(value), _) => Self::Frequency(value),
            (None, Some(value)) => Self::Wavelength(value),
            (None, None) => Self::None,
        }
    }

    /// `RESTFRQ` and `RESTWAV` for WCSLIB, of which at most one is not zero.
    fn keywords(self) -> Result<(f64, f64), Error> {
        let (value, keywords) = match self {
            Self::None => return Ok((0.0, 0.0)),
            Self::Frequency(value) => (value, (value, 0.0)),
            Self::Wavelength(value) => (value, (0.0, value)),
        };
        if value.is_finite() && value > 0.0 {
            Ok(keywords)
        } else {
            Err(Error::invalid("rest", "must be positive and finite"))
        }
    }
}

/// Run `call` and mark all elements as invalid if it fails.
pub(crate) fn invalidate_on_error(
    output: &mut [f64],
    status: &mut [Status],
    call: impl FnOnce(&mut [f64], &mut [Status]) -> Result<(), Error>,
) -> Result<(), Error> {
    let result = call(output, status);
    if result.is_err() {
        output.fill(f64::NAN);
        status.fill(Status::from_wcslib(1));
    }
    result
}

/// Run `call` on chunks of at most [`CHUNK`] elements, and once for an empty
/// input. Elements without a finite input or result are marked as invalid.
/// `call` never sees an input that is not finite. Its last argument is WCSLIB's
/// status of each element.
pub(crate) fn transform(
    input: &[f64],
    output: &mut [f64],
    status: &mut [Status],
    mut call: impl FnMut(&[f64], &mut [f64], &mut [u32]) -> Result<(), Error>,
) -> Result<(), Error> {
    if output.len() != input.len() || status.len() != input.len() {
        return Err(Error::invalid(
            "output",
            "does not match the length of the input",
        ));
    }
    if input.is_empty() {
        return call(input, output, &mut []);
    }
    let chunks = input
        .chunks(CHUNK)
        .zip(output.chunks_mut(CHUNK))
        .zip(status.chunks_mut(CHUNK));
    for ((input, output), status) in chunks {
        let mut stat = [0; CHUNK];
        let stat = &mut stat[..input.len()];
        if input.iter().all(|value| value.is_finite()) {
            call(input, output, stat)?;
        } else if let Some(&finite) = input.iter().find(|value| value.is_finite()) {
            // Put a finite element of the chunk in place of the others.
            let mut buffer = [finite; CHUNK];
            for (target, &value) in buffer.iter_mut().zip(input) {
                if value.is_finite() {
                    *target = value;
                }
            }
            call(&buffer[..input.len()], output, stat)?;
        }
        for (((input, output), status), &stat) in input.iter().zip(output).zip(status).zip(&*stat) {
            *status = Status::of_input(&[*input]);
            if status.is_valid() {
                *status = Status::from_wcslib(u32::from(stat != 0));
            }
            if status.is_valid() {
                *status = Status::of_output(&[*output]);
            }
            if !status.is_valid() {
                *output = f64::NAN;
            }
        }
    }
    Ok(())
}

/// Mark results that are not finite, and remove values that are marked.
fn invalidate(values: &mut [f64], status: &mut [u32]) {
    for (value, status) in values.iter_mut().zip(status) {
        if *status != 0 || !value.is_finite() {
            *status = 1;
            *value = f64::NAN;
        }
    }
}

/// Variables a and b that WCSLIB relates directly, and the names of its
/// converters from a to b and from b to a. `PAIRS` in `shim/spectral.c` has
/// the same order.
const PAIRS: [(SpectralVariable, SpectralVariable, [&str; 2]); 13] = [
    (Frequency, AngularFrequency, ["freqafrq", "afrqfreq"]),
    (Frequency, Energy, ["freqener", "enerfreq"]),
    (Frequency, WaveNumber, ["freqwavn", "wavnfreq"]),
    (Frequency, RadioVelocity, ["freqvrad", "vradfreq"]),
    (Frequency, VacuumWavelength, ["freqwave", "wavefreq"]),
    (Frequency, AirWavelength, ["freqawav", "awavfreq"]),
    (Frequency, Velocity, ["freqvelo", "velofreq"]),
    (VacuumWavelength, OpticalVelocity, ["wavevopt", "voptwave"]),
    (VacuumWavelength, Redshift, ["wavezopt", "zoptwave"]),
    (VacuumWavelength, AirWavelength, ["waveawav", "awavwave"]),
    (VacuumWavelength, Velocity, ["wavevelo", "velowave"]),
    (AirWavelength, Velocity, ["awavvelo", "veloawav"]),
    (Velocity, Beta, ["velobeta", "betavelo"]),
];

/// Index of the converter from `from` to `to`, and of the derivative of
/// `from` with respect to `to`.
fn direct(from: SpectralVariable, to: SpectralVariable) -> Option<usize> {
    PAIRS.iter().enumerate().find_map(|(index, &(a, b, _))| {
        if (from, to) == (a, b) {
            Some(2 * index)
        } else if (from, to) == (b, a) {
            Some(2 * index + 1)
        } else {
            None
        }
    })
}

/// Convert values from one spectral variable to another.
///
/// WCSLIB has direct converters between the four basic variables, and
/// between each basic variable and the ones that are linear in it:
///
/// | Basic variable | Linear in it |
/// | --- | --- |
/// | [`Frequency`] | [`AngularFrequency`], [`Energy`], [`WaveNumber`], [`RadioVelocity`] |
/// | [`VacuumWavelength`] | [`OpticalVelocity`], [`Redshift`] |
/// | [`AirWavelength`] | |
/// | [`Velocity`] | [`Beta`] |
///
/// Other conversions go through the basic variables in up to three steps,
/// for example [`Energy`], [`Frequency`], [`VacuumWavelength`], [`Redshift`].
///
/// A conversion between a wave variable and a velocity variable (see
/// [`SpectralVariable::is_velocity`]) needs a rest value. Others ignore it.
///
/// ```
/// use wcslib_rust::spectral::{RestValue, SpectralVariable, convert};
///
/// // Redshift of the H-alpha line (656.46 nm in vacuum) seen at 700 nm
/// let redshift = convert(
///     SpectralVariable::VacuumWavelength,
///     SpectralVariable::Redshift,
///     RestValue::Wavelength(656.46e-9),
///     &[700.0e-9],
/// )?;
/// assert!((redshift.values()[0] - 0.06632).abs() < 1e-5);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::InvalidArgument`] if a rest value is needed but missing,
/// or if it is not positive and finite.
#[doc(alias = "freqafrq")]
#[doc(alias = "afrqfreq")]
#[doc(alias = "freqener")]
#[doc(alias = "enerfreq")]
#[doc(alias = "freqwavn")]
#[doc(alias = "wavnfreq")]
#[doc(alias = "freqvrad")]
#[doc(alias = "vradfreq")]
#[doc(alias = "freqwave")]
#[doc(alias = "wavefreq")]
#[doc(alias = "freqawav")]
#[doc(alias = "awavfreq")]
#[doc(alias = "freqvelo")]
#[doc(alias = "velofreq")]
#[doc(alias = "wavevopt")]
#[doc(alias = "voptwave")]
#[doc(alias = "wavezopt")]
#[doc(alias = "zoptwave")]
#[doc(alias = "waveawav")]
#[doc(alias = "awavwave")]
#[doc(alias = "wavevelo")]
#[doc(alias = "velowave")]
#[doc(alias = "awavvelo")]
#[doc(alias = "veloawav")]
#[doc(alias = "velobeta")]
#[doc(alias = "betavelo")]
pub fn convert(
    from: SpectralVariable,
    to: SpectralVariable,
    rest: RestValue,
    values: &[f64],
) -> Result<Coordinates, Error> {
    let mut output = Coordinates::new(values.len(), 1);
    let (converted, status) = output.slices();
    convert_into(from, to, rest, values, converted, status)?;
    Ok(output)
}

/// Like [`convert`], but write into the caller's slices.
///
/// # Errors
///
/// As [`convert`], and [`Error::InvalidArgument`] if the slices differ in
/// length. After an error the output holds NaN and every status is invalid.
pub fn convert_into(
    from: SpectralVariable,
    to: SpectralVariable,
    rest: RestValue,
    values: &[f64],
    output: &mut [f64],
    status: &mut [Status],
) -> Result<(), Error> {
    invalidate_on_error(output, status, |output, status| {
        convert_chain(from, to, rest, values, output, status)
    })
}

fn convert_chain(
    from: SpectralVariable,
    to: SpectralVariable,
    rest: RestValue,
    values: &[f64],
    output: &mut [f64],
    status: &mut [Status],
) -> Result<(), Error> {
    ffi::init()?;
    let (restfrq, restwav) = match rest.keywords()? {
        (0.0, 0.0) if from.is_velocity() != to.is_velocity() => {
            return Err(Error::invalid("rest", "is needed for this conversion"));
        }
        // The rest value cancels out between two velocities or two wave
        // variables. Use 1 m, as `spctrne` does.
        (0.0, 0.0) => (C, 1.0),
        (0.0, restwav) => (C / restwav, restwav),
        (restfrq, _) => (restfrq, C / restfrq),
    };

    // The chain from variable to variable, without repeated ones.
    let chain = [from, from.basic(), to.basic(), to];
    let steps = [0, 1, 2].map(|index| {
        let (a, b) = (chain[index], chain[index + 1]);
        (from != to && a != b).then(|| Step::new(a, b, restfrq, restwav))
    });

    transform(values, output, status, |input, output, status| {
        let mut current = [0.0; CHUNK];
        let current = &mut current[..input.len()];
        let mut stat = [0u32; CHUNK];
        let stat = &mut stat[..input.len()];
        output.copy_from_slice(input);
        status.fill(0);
        for step in steps.iter().flatten() {
            current.copy_from_slice(output);
            step.run(current, output, stat)?;
            for (status, stat) in status.iter_mut().zip(&*stat) {
                *status |= stat;
            }
            invalidate(output, status);
        }
        Ok(())
    })
}

/// One call of a WCSLIB converter.
struct Step {
    converter: usize,
    rest: f64,
}

impl Step {
    fn new(from: SpectralVariable, to: SpectralVariable, restfrq: f64, restwav: f64) -> Self {
        let Some(converter) = direct(from, to) else {
            unreachable!("the chain has direct pairs only: {from} to {to}")
        };
        // WCSLIB's converters from and to frequency take the rest frequency,
        // the others the rest wavelength. Some ignore it.
        let rest = if from == Frequency || to == Frequency {
            restfrq
        } else {
            restwav
        };
        Self { converter, rest }
    }

    fn run(&self, input: &[f64], output: &mut [f64], stat: &mut [u32]) -> Result<(), Error> {
        // SAFETY: the converter number is valid and the three slices have the
        // same length of at most CHUNK. Two of them are exclusive borrows, so
        // none overlap.
        let status = unsafe {
            native::wcsr_spx_convert(
                self.converter as c_int,
                self.rest,
                input.len() as c_int,
                input.as_ptr(),
                output.as_mut_ptr(),
                stat.as_mut_ptr().cast(),
            )
        };
        if status == 0 {
            return Ok(());
        }
        // SAFETY: the shim accepts any status.
        if ErrorKind::from_shim(unsafe { native::wcsr_spx_kind(status) }) == ErrorKind::InvalidWorld
        {
            return Ok(());
        }
        let (_, _, functions) = PAIRS[self.converter / 2];
        Err(spx_error(functions[self.converter % 2], status, ShimError::new()).into())
    }
}

/// One spectral value expressed in all spectral variables, with derivatives.
///
/// Wraps `struct spxprm`.
///
/// ```
/// use wcslib_rust::spectral::{RestValue, SpectralVariable, SpectralVariables};
///
/// let point = SpectralVariables::new(
///     SpectralVariable::Velocity,
///     4.3e5,
///     RestValue::Frequency(1420.40595e6),
/// )?;
/// let frequency = point.get(SpectralVariable::Frequency).unwrap();
/// assert!((frequency - 1.41837e9).abs() < 1e4);
/// // Channel width in Hz for 1 km/s in relativistic velocity
/// let width = 1.0e3
///     * point
///         .derivative(SpectralVariable::Frequency, SpectralVariable::Velocity)
///         .unwrap();
/// assert!((width + 4731.0).abs() < 5.0);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
#[doc(alias = "spxprm")]
#[derive(Debug, Clone, PartialEq)]
pub struct SpectralVariables {
    rest: [f64; 2],
    has_waves: bool,
    has_velocities: bool,
    values: [f64; 11],
    derivatives: [f64; 26],
}

impl SpectralVariables {
    /// Compute all variables from one. Wraps `specx`.
    ///
    /// Without a rest value only the wave variables or only the velocity
    /// variables are available, depending on the kind of `variable`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] with [`ErrorKind::InvalidSpectral`] for a
    /// value without counterparts, such as a frequency of zero, and
    /// [`Error::InvalidArgument`] for a value that is not finite or has no
    /// finite counterpart, such as a relativistic velocity above c, and for an
    /// invalid rest value. Other values without physical meaning are accepted,
    /// see the [module documentation](self#invalid-elements).
    #[doc(alias = "specx")]
    pub fn new(variable: SpectralVariable, value: f64, rest: RestValue) -> Result<Self, Error> {
        ffi::init()?;
        let (restfrq, restwav) = rest.keywords()?;
        if !value.is_finite() {
            return Err(Error::invalid("value", "must be finite"));
        }
        let code = ffi::field_from_str::<5>("variable", variable.code())?;
        let mut output = Self {
            rest: [0.0; 2],
            has_waves: false,
            has_velocities: false,
            values: [0.0; 11],
            derivatives: [0.0; 26],
        };
        let mut available = [0; 2];
        let mut error = ShimError::new();
        // SAFETY: code is NUL-terminated and the arrays have the sizes that
        // the shim declares.
        let status = unsafe {
            native::wcsr_specx(
                code.as_ptr(),
                value,
                restfrq,
                restwav,
                output.rest.as_mut_ptr(),
                available.as_mut_ptr(),
                output.values.as_mut_ptr(),
                output.derivatives.as_mut_ptr(),
                &mut error,
            )
        };
        if status != 0 {
            return Err(spx_error("specx", status, error).into());
        }
        if output.values.iter().any(|value| !value.is_finite()) {
            return Err(Error::invalid(
                "value",
                "has no finite counterpart in other variables",
            ));
        }
        output.has_waves = available[0] != 0;
        output.has_velocities = available[1] != 0;
        Ok(output)
    }

    /// The value in `variable`, or `None` if it needs a rest value that was
    /// not given.
    #[must_use]
    pub fn get(&self, variable: SpectralVariable) -> Option<f64> {
        self.has(variable).then(|| self.values[variable as usize])
    }

    /// The derivative of the variable `of` with respect to `with_respect_to`.
    ///
    /// Available for the pairs that WCSLIB converts directly, see
    /// [`convert`]. `None` for other pairs, and for pairs that need a rest
    /// value that was not given. Also `None` for a derivative that is not
    /// finite, such as one with respect to a velocity that rounds to c.
    #[must_use]
    pub fn derivative(
        &self,
        of: SpectralVariable,
        with_respect_to: SpectralVariable,
    ) -> Option<f64> {
        direct(of, with_respect_to)
            .filter(|_| self.has(of) && self.has(with_respect_to))
            .map(|index| self.derivatives[index])
            .filter(|derivative| derivative.is_finite())
    }

    /// The rest frequency in Hz, if a rest value was given.
    #[must_use]
    pub fn rest_frequency(&self) -> Option<f64> {
        (self.rest[0] != 0.0).then_some(self.rest[0])
    }

    /// The rest wavelength in vacuum in m, if a rest value was given.
    #[must_use]
    pub fn rest_wavelength(&self) -> Option<f64> {
        (self.rest[1] != 0.0).then_some(self.rest[1])
    }

    fn has(&self, variable: SpectralVariable) -> bool {
        if variable.is_velocity() {
            self.has_velocities
        } else {
            self.has_waves
        }
    }
}

/// How pixels map to a spectral variable: the algorithm code of a `CTYPE`.
///
/// `X2P` stands for an axis that is linear in the basic variable X, while the
/// variable of the axis is linear in P. The letters are F for frequency, W
/// for wavelength in vacuum, A for wavelength in air and V for relativistic
/// velocity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpectralAlgorithm {
    /// Linear in the variable of the axis (no code).
    Linear,
    /// `F2W`: linear in frequency.
    F2W,
    /// `F2A`: linear in frequency.
    F2A,
    /// `F2V`: linear in frequency.
    F2V,
    /// `W2F`: linear in wavelength in vacuum.
    W2F,
    /// `W2A`: linear in wavelength in vacuum.
    W2A,
    /// `W2V`: linear in wavelength in vacuum.
    W2V,
    /// `A2F`: linear in wavelength in air.
    A2F,
    /// `A2W`: linear in wavelength in air.
    A2W,
    /// `A2V`: linear in wavelength in air.
    A2V,
    /// `V2F`: linear in relativistic velocity.
    V2F,
    /// `V2W`: linear in relativistic velocity.
    V2W,
    /// `V2A`: linear in relativistic velocity.
    V2A,
    /// `GRI`: detector behind a grism in vacuum, see [`GrismParameters`].
    GrismVacuum,
    /// `GRA`: detector behind a grism in air, see [`GrismParameters`].
    GrismAir,
    /// `LOG`: logarithmic, see the module [`logarithmic`](crate::logarithmic).
    Logarithmic,
    /// `TAB`: lookup table.
    Tabular,
}

impl SpectralAlgorithm {
    const ALL: [Self; 17] = [
        Self::Linear,
        Self::F2W,
        Self::F2A,
        Self::F2V,
        Self::W2F,
        Self::W2A,
        Self::W2V,
        Self::A2F,
        Self::A2W,
        Self::A2V,
        Self::V2F,
        Self::V2W,
        Self::V2A,
        Self::GrismVacuum,
        Self::GrismAir,
        Self::Logarithmic,
        Self::Tabular,
    ];

    /// The three-letter FITS code, or an empty string for a linear axis.
    #[must_use]
    pub fn code(self) -> &'static str {
        match self {
            Self::Linear => "",
            Self::F2W => "F2W",
            Self::F2A => "F2A",
            Self::F2V => "F2V",
            Self::W2F => "W2F",
            Self::W2A => "W2A",
            Self::W2V => "W2V",
            Self::A2F => "A2F",
            Self::A2W => "A2W",
            Self::A2V => "A2V",
            Self::V2F => "V2F",
            Self::V2W => "V2W",
            Self::V2A => "V2A",
            Self::GrismVacuum => "GRI",
            Self::GrismAir => "GRA",
            Self::Logarithmic => "LOG",
            Self::Tabular => "TAB",
        }
    }

    /// The algorithm of a three-letter FITS code. An empty code is linear.
    #[must_use]
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|algorithm| algorithm.code() == code)
    }

    /// Whether the axis needs [`GrismParameters`].
    #[must_use]
    pub fn is_grism(self) -> bool {
        matches!(self, Self::GrismVacuum | Self::GrismAir)
    }
}

/// A valid spectral `CTYPE`: a variable and an algorithm that fit together.
///
/// Parse one with [`str::parse`] or combine the parts with
/// [`SpectralType::new`]. `Display` prints the `CTYPE`.
///
/// ```
/// use wcslib_rust::spectral::{SpectralAlgorithm, SpectralType, SpectralVariable};
///
/// let ctype: SpectralType = "ZOPT-F2W".parse()?;
/// assert_eq!(ctype.variable(), SpectralVariable::Redshift);
/// assert_eq!(ctype.algorithm(), SpectralAlgorithm::F2W);
/// assert_eq!(ctype.name(), "Redshift");
/// assert_eq!(ctype.linear_in(), Some(SpectralVariable::Frequency));
/// assert!(ctype.requires_rest());
/// assert_eq!(ctype.to_string(), "ZOPT-F2W");
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpectralType {
    variable: SpectralVariable,
    algorithm: SpectralAlgorithm,
    linear_in: Option<SpectralVariable>,
    requires_rest: bool,
    name: String,
    unit: String,
}

impl SpectralType {
    /// Combine a variable with an algorithm. Wraps `spctype`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] if they
    /// do not fit together, such as redshift with `W2F`.
    #[doc(alias = "spctype")]
    pub fn new(variable: SpectralVariable, algorithm: SpectralAlgorithm) -> Result<Self, Error> {
        ctype_text(variable, algorithm).parse()
    }

    /// The variable in which the axis is expressed (the S-type).
    #[must_use]
    pub fn variable(&self) -> SpectralVariable {
        self.variable
    }

    /// The algorithm.
    #[must_use]
    pub fn algorithm(&self) -> SpectralAlgorithm {
        self.algorithm
    }

    /// The basic variable in which the axis is linear (the X-type).
    ///
    /// `None` for logarithmic and tabular axes. A grism axis is linear in the
    /// grism parameter, which is a function of the wavelength given here.
    #[must_use]
    pub fn linear_in(&self) -> Option<SpectralVariable> {
        self.linear_in
    }

    /// Whether coordinates on this axis depend on a rest value.
    #[must_use]
    pub fn requires_rest(&self) -> bool {
        self.requires_rest
    }

    /// WCSLIB's name of the variable, such as `Optical velocity`.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// SI unit of the variable in FITS notation, empty without a unit.
    #[must_use]
    pub fn unit(&self) -> &str {
        &self.unit
    }

    /// The linear variable at the reference point of an axis. Wraps `spcspxe`.
    ///
    /// `crval` is the reference value of the axis. Multiply the pixel width
    /// `CDELT` by the returned derivative to get the pixel width in the
    /// linear variable. [`SpectralType::reference_from_linear`] is the inverse.
    ///
    /// ```
    /// use wcslib_rust::spectral::{RestValue, SpectralType};
    ///
    /// let ctype: SpectralType = "WAVE-F2W".parse()?;
    /// let frequency = ctype.reference_to_linear(0.2, RestValue::None)?;
    /// assert!((frequency.value - 1.49896229e9).abs() < 1e-3);
    /// # Ok::<(), wcslib_rust::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] for
    /// logarithmic and tabular axes and for a missing rest value. Returns that
    /// or [`Error::InvalidArgument`] for a value that is not finite or has no
    /// finite counterpart.
    #[doc(alias = "spcspxe")]
    #[doc(alias = "spcspx")]
    pub fn reference_to_linear(
        &self,
        crval: f64,
        rest: RestValue,
    ) -> Result<ReferenceValue, Error> {
        self.reference("spcspxe", native::wcsr_spcspxe, crval, rest)
    }

    /// The reference value of an axis from its linear variable. Wraps
    /// `spcxpse`.
    ///
    /// `value` is the value of the linear variable at the reference point.
    /// The result is the `CRVAL` of the axis. Multiply the pixel width in the
    /// linear variable by the returned derivative to get `CDELT`.
    ///
    /// # Errors
    ///
    /// As [`SpectralType::reference_to_linear`].
    #[doc(alias = "spcxpse")]
    #[doc(alias = "spcxps")]
    pub fn reference_from_linear(
        &self,
        value: f64,
        rest: RestValue,
    ) -> Result<ReferenceValue, Error> {
        self.reference("spcxpse", native::wcsr_spcxpse, value, rest)
    }

    fn reference(
        &self,
        function: &'static str,
        call: native::Reference,
        input: f64,
        rest: RestValue,
    ) -> Result<ReferenceValue, Error> {
        ffi::init()?;
        let (restfrq, restwav) = rest.keywords()?;
        if !input.is_finite() {
            return Err(Error::invalid("crval", "must be finite"));
        }
        let ctype = self.field()?;
        let mut output = ReferenceValue {
            value: 0.0,
            derivative: 0.0,
        };
        let mut error = ShimError::new();
        // SAFETY: ctype is NUL-terminated, the others are local values.
        let status = unsafe {
            call(
                ctype.as_ptr(),
                input,
                restfrq,
                restwav,
                &mut output.value,
                &mut output.derivative,
                &mut error,
            )
        };
        if status != 0 {
            return Err(spc_error(function, status, error).into());
        }
        if !output.value.is_finite() || !output.derivative.is_normal() {
            return Err(NO_COUNTERPART);
        }
        Ok(output)
    }

    fn field(&self) -> Result<[c_char; 9], Error> {
        ffi::field_from_str("spectral_type", &self.to_string())
    }
}

const NO_COUNTERPART: Error =
    Error::invalid("crval", "has no finite counterpart on the other axis");

/// Result of [`SpectralType::reference_to_linear`] and its inverse.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct ReferenceValue {
    /// The value at the reference point in SI units.
    pub value: f64,
    /// Derivative of this value with respect to the input value.
    pub derivative: f64,
}

fn ctype_text(variable: SpectralVariable, algorithm: SpectralAlgorithm) -> String {
    match algorithm {
        SpectralAlgorithm::Linear => variable.code().to_owned(),
        _ => format!("{variable}-{}", algorithm.code()),
    }
}

/// Prints the `CTYPE` keyvalue, without trailing blanks.
impl fmt::Display for SpectralType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(&ctype_text(self.variable, self.algorithm))
    }
}

/// Analyses a `CTYPE` keyvalue. Wraps `spctype`.
///
/// Trailing blanks are ignored. A code such as `F2F` in `FREQ-F2F` means a
/// linear axis and is dropped. The form `FREQ-F2?`, in which WCSLIB functions
/// accept an open last letter, is an error.
///
/// # Errors
///
/// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] for an
/// unknown variable or an algorithm that does not fit it, and
/// [`Error::InvalidArgument`] for an unknown algorithm code.
impl FromStr for SpectralType {
    type Err = Error;

    #[doc(alias = "spctype")]
    #[doc(alias = "spctyp")]
    fn from_str(text: &str) -> Result<Self, Error> {
        ffi::init()?;
        let text = text.trim_end_matches(' ');
        let unknown = Error::invalid("code", "has an unknown spectral algorithm");
        let algorithm = match text.get(4..) {
            None | Some("") => Some(SpectralAlgorithm::Linear),
            // WCSLIB checks that the letter fits the variable.
            Some("-F2F" | "-W2W" | "-A2A" | "-V2V") => Some(SpectralAlgorithm::Linear),
            Some(code) => code
                .strip_prefix('-')
                .and_then(SpectralAlgorithm::from_code)
                .filter(|&algorithm| algorithm != SpectralAlgorithm::Linear),
        }
        .ok_or(unknown)?;
        let ctype = ffi::field_from_str::<9>("code", text)?;
        let mut code = [0; 5];
        let mut name = [0; 22];
        let mut unit = [0; 8];
        let mut linear = 0;
        let mut rest = 0;
        let mut error = ShimError::new();
        // SAFETY: ctype is NUL-terminated and the arrays have the sizes that
        // the shim declares.
        let status = unsafe {
            native::wcsr_spctype(
                ctype.as_ptr(),
                code.as_mut_ptr(),
                name.as_mut_ptr(),
                unit.as_mut_ptr(),
                &mut linear,
                &mut rest,
                &mut error,
            )
        };
        if status != 0 {
            return Err(spc_error("spctype", status, error).into());
        }
        Ok(Self {
            variable: SpectralVariable::from_code(&ffi::string_from_field(&code)).ok_or(
                Error::invalid("code", "has a spectral variable that is not supported"),
            )?,
            algorithm,
            linear_in: SpectralVariable::from_basic_letter(linear),
            // 3 means that the rest value cancels out.
            requires_rest: rest % 3 != 0,
            name: ffi::string_from_field(&name),
            unit: ffi::string_from_field(&unit),
        })
    }
}

/// The type to translate a spectral axis to.
///
/// Convert a [`SpectralVariable`] to leave the algorithm to WCSLIB, which
/// chooses the one that keeps the pixels where they are. Convert a
/// [`SpectralType`] to ask for a certain algorithm. It is an error if that does
/// not fit the axis.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpectralTarget(String);

impl SpectralTarget {
    /// The type for WCSLIB, which fills in an open algorithm.
    fn field(&self) -> Result<[c_char; 9], Error> {
        ffi::field_from_str("target", &self.0)
    }
}

impl From<SpectralVariable> for SpectralTarget {
    fn from(variable: SpectralVariable) -> Self {
        Self(format!("{}-???", variable.code()))
    }
}

impl From<SpectralType> for SpectralTarget {
    fn from(spectral_type: SpectralType) -> Self {
        Self::from(&spectral_type)
    }
}

impl From<&SpectralType> for SpectralTarget {
    fn from(spectral_type: &SpectralType) -> Self {
        // Blanks stand for a linear axis.
        Self(format!("{spectral_type:<8}"))
    }
}

/// Type, reference value and pixel width of a spectral axis.
#[derive(Debug, Clone, PartialEq)]
pub struct SpectralAxis {
    /// The `CTYPE` keyvalue.
    pub spectral_type: SpectralType,
    /// The `CRVAL` keyvalue, in SI units.
    pub crval: f64,
    /// The `CDELT` keyvalue, in SI units.
    pub cdelt: f64,
}

impl SpectralAxis {
    /// Describe the same axis in another variable. Wraps `spctrne`.
    ///
    /// The result has the same pixels. For a [`SpectralVariable`], the algorithm
    /// of the new type follows from the old type. A rest value is needed between
    /// a wave variable and a velocity variable.
    ///
    /// ```
    /// use wcslib_rust::spectral::{RestValue, SpectralAxis, SpectralVariable};
    ///
    /// let axis = SpectralAxis {
    ///     spectral_type: "FREQ".parse()?,
    ///     crval: 1.4e9,
    ///     cdelt: 1.0e4,
    /// };
    /// let rest = RestValue::Frequency(1.42040575e9);
    /// let velocity = axis.translate(SpectralVariable::OpticalVelocity, rest)?;
    /// assert_eq!(velocity.spectral_type.to_string(), "VOPT-F2W");
    /// assert!((velocity.crval - 4.3696e6).abs() < 1e3);
    /// assert!(velocity.cdelt < 0.0);
    /// # Ok::<(), wcslib_rust::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] for
    /// logarithmic and tabular axes and for a missing rest value. Returns that
    /// or [`Error::InvalidArgument`] for a value that is not finite or has no
    /// finite counterpart, and for a `CDELT` of zero.
    #[doc(alias = "spctrne")]
    #[doc(alias = "spctrn")]
    pub fn translate(
        &self,
        target: impl Into<SpectralTarget>,
        rest: RestValue,
    ) -> Result<Self, Error> {
        let mut target = target.into().field()?;
        ffi::init()?;
        let (restfrq, restwav) = rest.keywords()?;
        if !self.crval.is_finite() || !self.cdelt.is_finite() {
            return Err(Error::invalid("crval, cdelt", "must be finite"));
        }
        if self.cdelt == 0.0 {
            return Err(Error::invalid("cdelt", "must not be zero"));
        }
        let source = self.spectral_type.field()?;
        let (mut crval, mut cdelt) = (0.0, 0.0);
        let mut error = ShimError::new();
        // SAFETY: both types are NUL-terminated arrays of nine characters,
        // the others are local values.
        let status = unsafe {
            native::wcsr_spctrne(
                source.as_ptr(),
                self.crval,
                self.cdelt,
                restfrq,
                restwav,
                target.as_mut_ptr(),
                &mut crval,
                &mut cdelt,
                &mut error,
            )
        };
        if status != 0 {
            return Err(spc_error("spctrne", status, error).into());
        }
        if !crval.is_finite() || !cdelt.is_finite() || cdelt == 0.0 {
            return Err(NO_COUNTERPART);
        }
        Ok(Self {
            spectral_type: ffi::string_from_field(&target).parse()?,
            crval,
            cdelt,
        })
    }
}

/// Result of [`translate_aips`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AipsTranslation {
    /// The standard type.
    pub spectral_type: SpectralType,
    /// The standard `SPECSYS` keyvalue of the Doppler frame, such as `LSRK`.
    /// `None` if neither argument names a frame.
    pub specsys: Option<String>,
}

/// Translate a spectral `CTYPE` of the AIPS convention. Wraps `spcaips`.
///
/// AIPS wrote the types `FREQ`, `VELO` and `FELO` with a Doppler frame, as in
/// `FELO-HEL`, or gave the frame in the keyword `VELREF`. `velref` is that
/// keyvalue, or 0 if it is missing:
///
/// | `VELREF` | Frame |
/// | --- | --- |
/// | 1 | `LSRK` |
/// | 2 | `BARYCENT` |
/// | 3 | `TOPOCENT` |
/// | 4 | `LSRD` |
/// | 5 | `GEOCENTR` |
/// | 6 | `SOURCE` |
/// | 7 | `GALACTOC` |
///
/// Add 256 for a radio velocity. `VELREF` takes precedence over the frame in
/// `ctype`. Returns `None` if there is nothing to translate.
///
/// ```
/// use wcslib_rust::spectral::translate_aips;
///
/// let velocity = translate_aips("VELO-LSR", 257)?.unwrap();
/// assert_eq!(velocity.spectral_type.to_string(), "VRAD");
/// assert_eq!(velocity.specsys.as_deref(), Some("LSRK"));
/// assert_eq!(translate_aips("VOPT-F2W", 0)?, None);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] for an
/// unknown `velref`, and [`Error::InvalidArgument`] if `ctype` is not ASCII or
/// longer than eight characters.
#[doc(alias = "spcaips")]
pub fn translate_aips(ctype: &str, velref: i32) -> Result<Option<AipsTranslation>, Error> {
    ffi::init()?;
    let ctype = ffi::field_from_str::<9>("ctype", ctype)?;
    let mut output = [0; 9];
    let mut specsys = [0; 9];
    // SAFETY: ctype is NUL-terminated, both outputs hold nine characters.
    let status = unsafe {
        native::wcsr_spcaips(
            ctype.as_ptr(),
            velref,
            output.as_mut_ptr(),
            specsys.as_mut_ptr(),
        )
    };
    match status {
        native::NO_CHANGE => Ok(None),
        0 => {
            let specsys = ffi::string_from_field(&specsys);
            Ok(Some(AipsTranslation {
                spectral_type: ffi::string_from_field(&output).parse()?,
                specsys: (!specsys.is_empty()).then_some(specsys),
            }))
        }
        _ => Err(spc_error("spcaips", status, ShimError::new()).into()),
    }
}

/// Parameters of a grism axis (`GRI` and `GRA`), the keyvalues `PVi_0` to
/// `PVi_6`.
///
/// The default has WCSLIB's default values, which describe no grating. Set
/// at least the ruling density and the order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GrismParameters {
    /// Ruling density of the grating in 1/m (`PVi_0`).
    pub ruling_density: f64,
    /// Interference order (`PVi_1`).
    pub order: f64,
    /// Angle of incidence in degrees (`PVi_2`).
    pub incidence: f64,
    /// Refractive index at the reference wavelength (`PVi_3`).
    pub refractive_index: f64,
    /// Derivative of the refractive index with respect to wavelength at the
    /// reference wavelength, in 1/m (`PVi_4`).
    pub dispersion: f64,
    /// Tilt of the grating in degrees (`PVi_5`).
    pub grating_tilt: f64,
    /// Tilt of the detector in degrees (`PVi_6`).
    pub detector_tilt: f64,
}

impl Default for GrismParameters {
    fn default() -> Self {
        Self {
            ruling_density: 0.0,
            order: 0.0,
            incidence: 0.0,
            refractive_index: 1.0,
            dispersion: 0.0,
            grating_tilt: 0.0,
            detector_tilt: 0.0,
        }
    }
}

/// A spectral axis, set up for transformations. Wraps `struct spcprm`.
///
/// The axis converts between intermediate world coordinates, which are
/// `CDELT * (pixel - CRPIX)`, and the spectral variable of its type.
///
/// ```
/// use wcslib_rust::spectral::{GrismParameters, RestValue, Spectral};
///
/// // The grism spectrograph of Figure 5 in WCS Paper III
/// let grism = GrismParameters {
///     ruling_density: 4.5e5,
///     order: 1.0,
///     incidence: 27.0,
///     refractive_index: 1.765,
///     dispersion: -1.077e6,
///     ..Default::default()
/// };
/// let axis = Spectral::with_grism("AWAV-GRA".parse()?, 7245.2e-10, RestValue::None, grism)?;
/// let x = 2.956e-10 * (1.0 - 719.8); // pixel 1
/// let wavelength = axis.intermediate_to_world(&[x])?;
/// assert!(wavelength.all_valid());
/// // A linear axis would give 512.0 nm.
/// assert!((wavelength.values()[0] - 529.834e-9).abs() < 1e-12);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
#[doc(alias = "spcprm")]
pub struct Spectral {
    native: NonNull<native::Spcprm>,
    spectral_type: SpectralType,
    crval: f64,
    rest: RestValue,
    grism: Option<GrismParameters>,
}

// SAFETY: the value owns its struct, which has no tie to a thread. It is not
// Sync, because transformations write the error record of the struct.
unsafe impl Send for Spectral {}

impl Spectral {
    /// Set up an axis from its type, `CRVAL` and rest value. Wraps `spcset`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] with [`ErrorKind::InvalidParameter`] for
    /// logarithmic and tabular types, for a missing rest value and for a
    /// reference value that WCSLIB rejects, such as a frequency of zero.
    /// Returns [`Error::InvalidArgument`] for values that are not finite, for
    /// grism types and if the values give no finite transformation.
    #[doc(alias = "spcset")]
    #[doc(alias = "spcini")]
    pub fn new(spectral_type: SpectralType, crval: f64, rest: RestValue) -> Result<Self, Error> {
        if spectral_type.algorithm.is_grism() {
            return Err(Error::invalid(
                "spectral_type",
                "is a grism type, which needs its parameters",
            ));
        }
        Self::build(spectral_type, crval, rest, None)
    }

    /// Set up a grism axis. Wraps `spcset`.
    ///
    /// # Errors
    ///
    /// As [`Spectral::new`], and [`Error::InvalidArgument`] unless the type
    /// is a grism type.
    #[doc(alias = "spcset")]
    #[doc(alias = "spcini")]
    pub fn with_grism(
        spectral_type: SpectralType,
        crval: f64,
        rest: RestValue,
        grism: GrismParameters,
    ) -> Result<Self, Error> {
        if !spectral_type.algorithm.is_grism() {
            return Err(Error::invalid("spectral_type", "is not a grism type"));
        }
        Self::build(spectral_type, crval, rest, Some(grism))
    }

    fn build(
        spectral_type: SpectralType,
        crval: f64,
        rest: RestValue,
        grism: Option<GrismParameters>,
    ) -> Result<Self, Error> {
        ffi::init()?;
        let (restfrq, restwav) = rest.keywords()?;
        let pv = grism.map(|grism| {
            [
                grism.ruling_density,
                grism.order,
                grism.incidence,
                grism.refractive_index,
                grism.dispersion,
                grism.grating_tilt,
                grism.detector_tilt,
            ]
        });
        if !crval.is_finite() || pv.iter().flatten().any(|value| !value.is_finite()) {
            return Err(Error::invalid("crval, grism", "must be finite"));
        }
        let variable = ffi::field_from_str::<5>("spectral_type", spectral_type.variable.code())?;
        let algorithm = ffi::field_from_str::<4>("spectral_type", spectral_type.algorithm.code())?;
        let mut native = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: both codes are NUL-terminated arrays of the declared sizes,
        // pv is null or points to seven values that outlive the call.
        let status = unsafe {
            native::wcsr_spc_new(
                variable.as_ptr(),
                algorithm.as_ptr(),
                crval,
                restfrq,
                restwav,
                pv.as_ref().map_or(ptr::null(), |pv| pv.as_ptr()),
                &mut native,
                &mut error,
            )
        };
        if status != 0 && status != native::NO_MEMORY {
            return Err(spc_error("spcset", status, error).into());
        }
        let axis = Self {
            native: NonNull::new(native).ok_or(Error::Allocation)?,
            spectral_type,
            crval,
            rest,
            grism,
        };
        let mut derived = [0.0; 6];
        // SAFETY: the struct is set up and the array holds six values.
        unsafe { native::wcsr_spc_derived(axis.native.as_ptr(), derived.as_mut_ptr()) };
        // The third value is the scale of the intermediate world coordinate.
        if derived.iter().any(|value| !value.is_finite()) || derived[2] == 0.0 {
            return Err(Error::invalid(
                "crval, grism",
                "give no finite transformation",
            ));
        }
        Ok(axis)
    }

    /// The type of the axis.
    #[must_use]
    pub fn spectral_type(&self) -> &SpectralType {
        &self.spectral_type
    }

    /// The reference value (`CRVAL`) in SI units.
    #[must_use]
    pub fn crval(&self) -> f64 {
        self.crval
    }

    /// The rest value.
    #[must_use]
    pub fn rest(&self) -> RestValue {
        self.rest
    }

    /// The grism parameters of a grism axis.
    #[must_use]
    pub fn grism(&self) -> Option<&GrismParameters> {
        self.grism.as_ref()
    }

    /// Convert intermediate world coordinates to spectral coordinates.
    ///
    /// Wraps `spcx2s`. Both are in the SI unit of the axis.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB rejects the whole call. Invalid
    /// elements are reported in the status.
    #[doc(alias = "spcx2s")]
    pub fn intermediate_to_world(&self, intermediate: &[f64]) -> Result<Coordinates, Error> {
        let mut output = Coordinates::new(intermediate.len(), 1);
        let (values, status) = output.slices();
        self.intermediate_to_world_into(intermediate, values, status)?;
        Ok(output)
    }

    /// Like [`Spectral::intermediate_to_world`], but write into the caller's
    /// slices.
    ///
    /// # Errors
    ///
    /// As [`Spectral::intermediate_to_world`], and
    /// [`Error::InvalidArgument`] if the slices differ in length. After an
    /// error the output holds NaN and every status is invalid.
    pub fn intermediate_to_world_into(
        &self,
        intermediate: &[f64],
        world: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.run("spcx2s", native::wcsr_spcx2s, intermediate, world, status)
    }

    /// Convert spectral coordinates to intermediate world coordinates.
    ///
    /// Wraps `spcs2x`. Both are in the SI unit of the axis.
    ///
    /// # Errors
    ///
    /// As [`Spectral::intermediate_to_world`].
    #[doc(alias = "spcs2x")]
    pub fn world_to_intermediate(&self, world: &[f64]) -> Result<Coordinates, Error> {
        let mut output = Coordinates::new(world.len(), 1);
        let (values, status) = output.slices();
        self.world_to_intermediate_into(world, values, status)?;
        Ok(output)
    }

    /// Like [`Spectral::world_to_intermediate`], but write into the caller's
    /// slices.
    ///
    /// # Errors
    ///
    /// As [`Spectral::intermediate_to_world_into`].
    pub fn world_to_intermediate_into(
        &self,
        world: &[f64],
        intermediate: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.run("spcs2x", native::wcsr_spcs2x, world, intermediate, status)
    }

    fn run(
        &self,
        function: &'static str,
        call: native::Transform,
        input: &[f64],
        output: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        let axis = self.native.as_ptr();
        let call = |input: &[f64], output: &mut [f64], stat: &mut [u32]| {
            let mut error = ShimError::new();
            // SAFETY: self owns a set-up struct and is not Sync, so this is the
            // only call that uses it. No reference into the struct exists.
            // The three slices have the same length of at most CHUNK.
            let status = unsafe {
                call(
                    axis,
                    input.len() as c_int,
                    input.as_ptr(),
                    output.as_mut_ptr(),
                    stat.as_mut_ptr().cast(),
                    &mut error,
                )
            };
            if status == 0 {
                return Ok(());
            }
            // SAFETY: the shim accepts any status.
            match ErrorKind::from_shim(unsafe { native::wcsr_spc_kind(status) }) {
                // The status of each element tells which ones are invalid.
                ErrorKind::InvalidPixel | ErrorKind::InvalidWorld => Ok(()),
                _ => Err(spc_error(function, status, error).into()),
            }
        };
        invalidate_on_error(output, status, |output, status| {
            transform(input, output, status, call)
        })
    }
}

impl Clone for Spectral {
    fn clone(&self) -> Self {
        // SAFETY: self owns a set-up struct, which the call only reads.
        let copy = unsafe { native::wcsr_spc_copy(self.native.as_ptr()) };
        let Some(native) = NonNull::new(copy) else {
            handle_alloc_error(Layout::new::<[f64; 32]>())
        };
        Self {
            native,
            spectral_type: self.spectral_type.clone(),
            ..*self
        }
    }
}

impl Drop for Spectral {
    #[doc(alias = "spcfree")]
    fn drop(&mut self) {
        // SAFETY: self owns the struct, and nothing uses it afterwards.
        unsafe { native::wcsr_spc_free(self.native.as_ptr()) };
    }
}

impl fmt::Debug for Spectral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Spectral")
            .field("spectral_type", &self.spectral_type.to_string())
            .field("crval", &self.crval)
            .field("rest", &self.rest)
            .field("grism", &self.grism)
            .finish()
    }
}

impl Wcs {
    /// Variable and algorithm of the spectral axis.
    ///
    /// With the reference value and [`RestValue`]
    /// it gives the transformation of this axis alone, see
    /// [`Spectral`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB does not recognize the type.
    #[doc(alias = "spc")]
    pub fn spectral_type(&self) -> Result<Option<SpectralType>, Error> {
        self.spectral_axis()
            .map(|axis| self.ctype()[axis].parse())
            .transpose()
    }

    /// Express the spectral axis in another variable. Wraps `wcssptr`.
    ///
    /// Give a [`SpectralVariable`], or a [`SpectralType`] such as `VOPT-F2W`.
    ///
    /// Pixels keep their physical meaning: an axis that is linear in
    /// frequency stays so, and WCSLIB chooses the algorithm code of the new
    /// [`ctype`](crate::WcsParams::ctype) to match, such as `VOPT-F2W`. The unit
    /// becomes the SI unit of the new variable. `SPECSYS`, `RESTFRQ` and
    /// `RESTWAV` stay the same.
    ///
    /// WCSLIB does not convert `CNAMEi`, `CRDERi`, `CSYERi` and `CZPHSi` of
    /// the axis. They still describe the old variable.
    ///
    /// ```
    /// use wcslib_rust::spectral::SpectralVariable;
    /// use wcslib_rust::{PixelOrigin, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(1)?;
    /// params.set_ctype(&["FREQ"])?;
    /// params.set_crval(&[1.42e9])?;
    /// let mut wcs = params.into_wcs()?;
    /// wcs.translate_spectral(SpectralVariable::VacuumWavelength)?;
    /// assert_eq!(wcs.ctype(), ["WAVE-F2W"]);
    /// let wave = wcs.pixel_to_world(&[0.0], PixelOrigin::OneBased)?;
    /// assert!((wave.values()[0] - 299_792_458.0 / 1.42e9).abs() < 1e-12);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] without a spectral axis, for a logarithmic
    /// or tabular one, or if the translation needs a rest frequency or
    /// wavelength that is not given. Returns [`Error::InvalidArgument`] if the
    /// reference value has no counterpart in the new variable, such as a velocity
    /// beyond that of light. The WCS is unchanged after an error.
    #[doc(alias = "wcssptr")]
    pub fn translate_spectral(&mut self, target: impl Into<SpectralTarget>) -> Result<(), Error> {
        // WCSLIB fills in the code that fits the axis.
        let mut ctype = target.into().field()?;
        let changed = self.changed("wcssptr", |wcs, error| {
            // SAFETY: wcs is set up and exclusive. ctype has nine characters
            // with its terminator.
            unsafe { native::wcsr_ops_translate_spectral(wcs, ctype.as_mut_ptr(), error) }
        })?;
        let values = [changed.crval(), changed.cdelt()];
        if !values.into_iter().flatten().all(|value| value.is_finite()) {
            return Err(NO_COUNTERPART);
        }
        *self = changed;
        Ok(())
    }
}

fn spx_error(function: &'static str, status: c_int, error: ShimError) -> LibraryError {
    // SAFETY: the shim accepts any status and returns a static text.
    let (kind, text) = unsafe {
        (
            ErrorKind::from_shim(native::wcsr_spx_kind(status)),
            ffi::status_text(native::wcsr_spx_text(status)),
        )
    };
    error.into_library_error(function, kind, status, &text)
}

fn spc_error(function: &'static str, status: c_int, error: ShimError) -> LibraryError {
    // SAFETY: the shim accepts any status and returns a static text.
    let (kind, text) = unsafe {
        (
            ErrorKind::from_shim(native::wcsr_spc_kind(status)),
            ffi::status_text(native::wcsr_spc_text(status)),
        )
    };
    error.into_library_error(function, kind, status, &text)
}

mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    use crate::ffi::ShimError;

    /// Opaque `struct spcprm`.
    #[repr(C)]
    pub struct Spcprm {
        _private: [u8; 0],
    }

    /// `SPCERR_NO_CHANGE`, returned by `wcsr_spcaips`.
    pub const NO_CHANGE: c_int = -1;
    /// `WCSR_SPC_NO_MEMORY`, returned by `wcsr_spc_new`.
    pub const NO_MEMORY: c_int = -2;

    pub type Transform = unsafe extern "C" fn(
        spc: *mut Spcprm,
        count: c_int,
        input: *const c_double,
        output: *mut c_double,
        stat: *mut c_int,
        error: *mut ShimError,
    ) -> c_int;

    pub type Reference = unsafe extern "C" fn(
        ctype: *const c_char,
        input: c_double,
        restfrq: c_double,
        restwav: c_double,
        value: *mut c_double,
        derivative: *mut c_double,
        error: *mut ShimError,
    ) -> c_int;

    unsafe extern "C" {
        pub fn wcsr_ops_translate_spectral(
            wcs: *mut c_void,
            ctype: *mut c_char,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spx_text(status: c_int) -> *const c_char;
        pub fn wcsr_spc_text(status: c_int) -> *const c_char;
        pub fn wcsr_spx_kind(status: c_int) -> c_int;
        pub fn wcsr_spc_kind(status: c_int) -> c_int;
        pub fn wcsr_specx(
            variable: *const c_char,
            value: c_double,
            restfrq: c_double,
            restwav: c_double,
            rest: *mut c_double,
            available: *mut c_int,
            values: *mut c_double,
            derivatives: *mut c_double,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spx_convert(
            pair: c_int,
            rest: c_double,
            count: c_int,
            input: *const c_double,
            output: *mut c_double,
            stat: *mut c_int,
        ) -> c_int;
        pub fn wcsr_spctype(
            ctype: *const c_char,
            stype: *mut c_char,
            name: *mut c_char,
            units: *mut c_char,
            xtype: *mut c_char,
            restreq: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spcspxe(
            ctype: *const c_char,
            crval: c_double,
            restfrq: c_double,
            restwav: c_double,
            value: *mut c_double,
            derivative: *mut c_double,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spcxpse(
            ctype: *const c_char,
            value: c_double,
            restfrq: c_double,
            restwav: c_double,
            crval: *mut c_double,
            derivative: *mut c_double,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spctrne(
            ctype: *const c_char,
            crval: c_double,
            cdelt: c_double,
            restfrq: c_double,
            restwav: c_double,
            target: *mut c_char,
            new_crval: *mut c_double,
            new_cdelt: *mut c_double,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spcaips(
            ctype: *const c_char,
            velref: c_int,
            output: *mut c_char,
            specsys: *mut c_char,
        ) -> c_int;
        pub fn wcsr_spc_new(
            variable: *const c_char,
            code: *const c_char,
            crval: c_double,
            restfrq: c_double,
            restwav: c_double,
            pv: *const c_double,
            output: *mut *mut Spcprm,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spc_copy(source: *const Spcprm) -> *mut Spcprm;
        pub fn wcsr_spc_free(spc: *mut Spcprm);
        pub fn wcsr_spc_derived(spc: *const Spcprm, derived: *mut c_double);
        pub fn wcsr_spcx2s(
            spc: *mut Spcprm,
            count: c_int,
            x: *const c_double,
            spec: *mut c_double,
            stat: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_spcs2x(
            spc: *mut Spcprm,
            count: c_int,
            spec: *const c_double,
            x: *mut c_double,
            stat: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
    }
}
