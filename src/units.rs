//! Unit parsing, translation and conversion. Wraps `wcsunits.h`.
//!
//! FITS headers state units as text such as `km/s` or `mJy/beam`
//! ([WCS Paper I](https://doi.org/10.1051/0004-6361:20021326), section 4).
//! This module
//!
//! - converts values between two unit strings with [`conversion`],
//! - splits a unit string into a scale and base dimensions with [`parse`],
//! - rewrites common non-standard spellings such as `KM/SEC` with
//!   [`translate`].
//!
//! ```
//! use wcslib_rust::units::{self, AmbiguousUnits};
//!
//! let to_si = units::conversion("km/s", "m/s")?;
//! assert_eq!(to_si.apply(2.5), 2500.0);
//!
//! // `parse` and `conversion` accept standard spellings only.
//! let unit = units::translate("KM/SEC", AmbiguousUnits::KEEP)?;
//! assert_eq!(unit.unit, "km/s");
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! # Unit strings
//!
//! A unit string is printable ASCII with at most 68 characters. It may stand
//! in square brackets, as in a FITS keyword comment: in
//! `[km/s] Radial velocity` only `km/s` is read. An empty string is a
//! dimensionless unit with scale 1.
//!
//! # Canonical units
//!
//! WCSLIB reduces units to SI base units, with degrees for plane angles and
//! the coulomb instead of the ampere. Counts, pixels, beams and other
//! FITS units are dimensions of their own, see [`Dimension`].
//!
//! An unmodified WCSLIB 8.10, for example a system library, assigns `V`, `F`,
//! `H`, `T`, `G` and `Wb` dimensions that differ from their SI definitions.
//! With such a library, conversions between multiples of the same unit, such as
//! `mV` to `V`, are not affected, but conversions to an expansion in other
//! units, such as `V` to `J/C`, fail.

use std::ffi::{CStr, c_char, c_int};
use std::fmt;

use crate::error::{Error, ErrorKind, LibraryError};
use crate::ffi::{self, FIELD, ShimError};

/// Conversion of values from one unit to another.
///
/// The converted value is `(scale * value + offset).powf(power)`. The offset
/// is nonzero only between logarithmic units, and the power differs from 1
/// only between `exp()` units. Made by [`conversion`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UnitConversion {
    /// Factor applied to the value first.
    pub scale: f64,
    /// Term added after scaling.
    pub offset: f64,
    /// Exponent applied last.
    pub power: f64,
}

impl UnitConversion {
    /// Convert one value.
    #[must_use]
    pub fn apply(&self, value: f64) -> f64 {
        let linear = self.scale * value + self.offset;
        if self.power == 1.0 {
            linear
        } else {
            linear.powf(self.power)
        }
    }

    /// Convert all `values` into a new vector.
    #[must_use]
    pub fn apply_slice(&self, values: &[f64]) -> Vec<f64> {
        values.iter().map(|&value| self.apply(value)).collect()
    }

    /// Convert all `values` in place.
    pub fn apply_in_place(&self, values: &mut [f64]) {
        for value in values {
            *value = self.apply(*value);
        }
    }
}

/// Derive the conversion from the unit `have` to the unit `want`.
///
/// Wraps `wcsunitse`. Both strings must use standard spellings, see
/// [`translate`]. Units in `log()` or `ln()` convert to each other, units in
/// `exp()` only to units in `exp()`.
///
/// ```
/// use wcslib_rust::units;
///
/// // log10 of a frequency in MHz to log10 of the frequency in Hz
/// let conversion = units::conversion("log(MHz)", "log(Hz)")?;
/// assert_eq!(conversion.apply(3.0), 9.0);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::Library`] with [`ErrorKind::InvalidUnit`] if a string is
/// not a valid unit, if the units have different dimensions or if their
/// functions do not match. Returns [`Error::InvalidArgument`] for text that
/// is not a unit string at all (see the [module documentation](self)).
#[doc(alias = "wcsunitse")]
#[doc(alias = "wcsunits")]
pub fn conversion(have: &str, want: &str) -> Result<UnitConversion, Error> {
    let result = raw_conversion(have, want)?;
    #[cfg(not(wcslib_fixes))]
    let result = with_offset_in_target_base(result, have, want)?;
    Ok(result)
}

#[cfg(not(wcslib_fixes))]
fn with_offset_in_target_base(
    result: UnitConversion,
    have: &str,
    want: &str,
) -> Result<UnitConversion, Error> {
    // From ln() to log() the offset must be a base 10 logarithm. Invert the
    // conversion from log() to ln() to get it.
    if result.offset != 0.0
        && parse(have)?.function == Some(UnitFunction::Ln)
        && parse(want)?.function == Some(UnitFunction::Log10)
    {
        let inverse = raw_conversion(want, have)?;
        return Ok(UnitConversion {
            scale: 1.0 / inverse.scale,
            offset: -inverse.offset / inverse.scale,
            power: 1.0,
        });
    }
    Ok(result)
}

fn raw_conversion(have: &str, want: &str) -> Result<UnitConversion, Error> {
    let have = unit_field(have)?;
    let want = unit_field(want)?;
    ffi::init()?;
    let mut result = UnitConversion {
        scale: 0.0,
        offset: 0.0,
        power: 1.0,
    };
    let mut error = ShimError::new();
    // SAFETY: both strings are NUL-terminated and all outputs are valid.
    let status = unsafe {
        native::wcsr_units_conversion(
            have.as_ptr(),
            want.as_ptr(),
            &mut result.scale,
            &mut result.offset,
            &mut result.power,
            &mut error,
        )
    };
    if status != 0 {
        return Err(library_error("wcsunitse", status, error).into());
    }
    Ok(result)
}

/// A unit string reduced to canonical units. Made by [`parse`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ParsedUnit {
    /// The function around the unit, as in `log(MHz)`. The scale and the
    /// exponents describe the unit inside.
    pub function: Option<UnitFunction>,
    /// Factor that converts a value to canonical units.
    pub scale: f64,
    exponents: [f64; Dimension::ALL.len()],
}

impl ParsedUnit {
    /// Exponent of one base dimension, zero if the unit does not contain it.
    #[must_use]
    pub fn exponent(&self, dimension: Dimension) -> f64 {
        self.exponents[dimension as usize]
    }

    /// The base dimensions with nonzero exponents.
    pub fn dimensions(&self) -> impl Iterator<Item = (Dimension, f64)> + '_ {
        Dimension::ALL
            .into_iter()
            .zip(self.exponents)
            .filter(|&(_, exponent)| exponent != 0.0)
    }

    /// Whether all exponents are zero.
    #[must_use]
    pub fn is_dimensionless(&self) -> bool {
        self.dimensions().next().is_none()
    }
}

/// Parse a standard FITS unit string.
///
/// Wraps `wcsulexe`. WCSLIB accepts text after a function and applies it to the
/// unit inside: `log(m)^2` is read as `log(m2)`.
///
/// ```
/// use wcslib_rust::units::{self, Dimension};
///
/// let unit = units::parse("mJy/beam")?;
/// assert!((unit.scale / 1e-29 - 1.0).abs() < 1e-14);
/// assert_eq!(unit.exponent(Dimension::Mass), 1.0);
/// assert_eq!(unit.exponent(Dimension::Time), -2.0);
/// assert_eq!(unit.exponent(Dimension::Beam), -1.0);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::Library`] with [`ErrorKind::InvalidUnit`] if the string is
/// not a valid unit, and [`Error::InvalidArgument`] for text that is not a
/// unit string at all (see the [module documentation](self)).
#[doc(alias = "wcsulexe")]
#[doc(alias = "wcsulex")]
pub fn parse(unit: &str) -> Result<ParsedUnit, Error> {
    let unit = unit_field(unit)?;
    ffi::init()?;
    let mut function = 0;
    let mut scale = 0.0;
    let mut exponents = [0.0; Dimension::ALL.len()];
    let mut error = ShimError::new();
    // SAFETY: the string is NUL-terminated, all outputs are valid, and the
    // shim checks at compile time that it writes one exponent per dimension.
    let status = unsafe {
        native::wcsr_units_parse(
            unit.as_ptr(),
            &mut function,
            &mut scale,
            exponents.as_mut_ptr(),
            &mut error,
        )
    };
    if status != 0 {
        return Err(library_error("wcsulexe", status, error).into());
    }
    let function = match function {
        0 => None,
        1 => Some(UnitFunction::Log10),
        2 => Some(UnitFunction::Ln),
        3 => Some(UnitFunction::Exp),
        _ => return Err(Error::InvalidArgument("unknown function around the unit")),
    };
    Ok(ParsedUnit {
        function,
        scale,
        exponents,
    })
}

/// A function around a unit, as in `log(MHz)`. `Display` writes the name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum UnitFunction {
    /// `log()`, the logarithm to base 10.
    Log10,
    /// `ln()`, the natural logarithm.
    Ln,
    /// `exp()`, the exponential function.
    Exp,
}

impl UnitFunction {
    /// The name in a unit string: `log`, `ln` or `exp`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Log10 => "log",
            Self::Ln => "ln",
            Self::Exp => "exp",
        }
    }
}

impl fmt::Display for UnitFunction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// A base dimension of WCSLIB's unit system.
///
/// Wraps the `WCSUNITS_*` indices, `wcsunits_types` and `wcsunits_units`.
/// `Display` writes the name.
#[doc(alias = "wcsunits_types")]
#[doc(alias = "wcsunits_units")]
#[doc(alias = "WCSUNITS_NTYPE")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Dimension {
    /// Plane angle in degrees.
    #[doc(alias = "WCSUNITS_PLANE_ANGLE")]
    PlaneAngle,
    /// Solid angle in steradians.
    #[doc(alias = "WCSUNITS_SOLID_ANGLE")]
    SolidAngle,
    /// Electric charge in coulombs.
    #[doc(alias = "WCSUNITS_CHARGE")]
    Charge,
    /// Amount of substance in moles.
    #[doc(alias = "WCSUNITS_MOLE")]
    Mole,
    /// Temperature in kelvins.
    #[doc(alias = "WCSUNITS_TEMPERATURE")]
    Temperature,
    /// Luminous intensity in candelas.
    #[doc(alias = "WCSUNITS_LUMINTEN")]
    LuminousIntensity,
    /// Mass in kilograms.
    #[doc(alias = "WCSUNITS_MASS")]
    Mass,
    /// Length in metres.
    #[doc(alias = "WCSUNITS_LENGTH")]
    Length,
    /// Time in seconds.
    #[doc(alias = "WCSUNITS_TIME")]
    Time,
    /// Beams, as in `Jy/beam`.
    #[doc(alias = "WCSUNITS_BEAM")]
    Beam,
    /// Bins and channels.
    #[doc(alias = "WCSUNITS_BIN")]
    Bin,
    /// Bits. A byte is 8 bits.
    #[doc(alias = "WCSUNITS_BIT")]
    Bit,
    /// Counts, photons and analogue-to-digital units.
    #[doc(alias = "WCSUNITS_COUNT")]
    Count,
    /// Stellar magnitudes.
    #[doc(alias = "WCSUNITS_MAGNITUDE")]
    Magnitude,
    /// Pixels.
    #[doc(alias = "WCSUNITS_PIXEL")]
    Pixel,
    /// Values relative to the Sun, the unit `Sun`.
    #[doc(alias = "WCSUNITS_SOLRATIO")]
    SolarRatio,
    /// Voxels.
    #[doc(alias = "WCSUNITS_VOXEL")]
    Voxel,
}

impl Dimension {
    /// All dimensions, in WCSLIB's order.
    pub const ALL: [Self; 17] = [
        Self::PlaneAngle,
        Self::SolidAngle,
        Self::Charge,
        Self::Mole,
        Self::Temperature,
        Self::LuminousIntensity,
        Self::Mass,
        Self::Length,
        Self::Time,
        Self::Beam,
        Self::Bin,
        Self::Bit,
        Self::Count,
        Self::Magnitude,
        Self::Pixel,
        Self::SolarRatio,
        Self::Voxel,
    ];

    /// WCSLIB's name of the dimension, for example `plane angle`.
    #[must_use]
    pub fn name(self) -> &'static str {
        // SAFETY: the shim has one entry per dimension and returns a constant
        // string of WCSLIB.
        unsafe { static_text(native::wcsr_units_dimension_name(self as c_int)) }
    }

    /// WCSLIB's name of the canonical unit, for example `degree`. `None` for
    /// dimensions that only count, such as pixels.
    #[must_use]
    pub fn unit(self) -> Option<&'static str> {
        // SAFETY: as in `name`.
        let unit = unsafe { static_text(native::wcsr_units_dimension_unit(self as c_int)) };
        (!unit.is_empty()).then_some(unit)
    }
}

impl fmt::Display for Dimension {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// How [`translate`] reads the letters `S`, `H` and `D`.
///
/// Headers often use them for seconds, hours and days, but the standard
/// defines them as siemens, henry and debye. A field that is `true` selects
/// the time unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct AmbiguousUnits {
    /// Translate `S` to `s`.
    pub seconds: bool,
    /// Translate `H` to `h`.
    pub hours: bool,
    /// Translate `D` to `d`.
    pub days: bool,
}

impl AmbiguousUnits {
    /// Keep `S`, `H` and `D` as they are. This is the default.
    pub const KEEP: Self = Self {
        seconds: false,
        hours: false,
        days: false,
    };
    /// Read `S`, `H` and `D` as seconds, hours and days.
    pub const AS_TIME: Self = Self {
        seconds: true,
        hours: true,
        days: true,
    };
}

/// Result of [`translate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Translation {
    /// The unit string after translation, without superfluous blanks.
    pub unit: String,
    /// Whether a unit name was replaced. Removed blanks alone do not count.
    pub changed: bool,
    /// Whether the input contains `S`, `H` or `D` as a unit, translated or
    /// not. See [`AmbiguousUnits`].
    pub ambiguous: bool,
}

/// Translate common non-standard unit names to the names of the standard.
///
/// Wraps `wcsutrne`. It knows names such as `DEG`, `degrees`, `KELVIN`,
/// `MHZ` or `SEC`, also in compound units, and keeps everything else. The
/// result is not checked: pass it to [`parse`] or [`conversion`].
/// The spellings `Ohm` and `ohm` are unified to one of them, depending on the
/// WCSLIB version. WCSLIB accepts both.
///
/// A blank after a number or a closing parenthesis means multiplication. An
/// unmodified WCSLIB 8.10, for example a system library, removes it: `10 s`
/// becomes `10s`, which [`parse`] refuses. Write `10.s` or `10*s` instead.
///
/// ```
/// use wcslib_rust::units::{self, AmbiguousUnits};
///
/// let unit = units::translate("KM/S", AmbiguousUnits::AS_TIME)?;
/// assert_eq!(unit.unit, "km/s");
/// assert!(unit.changed && unit.ambiguous);
///
/// let unit = units::translate("km/s", AmbiguousUnits::AS_TIME)?;
/// assert!(!unit.changed && !unit.ambiguous);
/// # Ok::<(), wcslib_rust::Error>(())
/// ```
///
/// # Errors
///
/// Returns [`Error::InvalidArgument`] for text that is not a unit string at
/// all (see the [module documentation](self)), and [`Error::Library`] with
/// [`ErrorKind::InvalidUnit`] if WCSLIB's scanner fails.
#[doc(alias = "wcsutrne")]
#[doc(alias = "wcsutrn")]
pub fn translate(unit: &str, ambiguous: AmbiguousUnits) -> Result<Translation, Error> {
    let mut field = ffi::field_from_str::<FIELD>(unit)?;
    ffi::init()?;
    let mut error = ShimError::new();
    // SAFETY: the field has the 72 bytes the shim asks for and is
    // NUL-terminated. A translated name is never longer than the original.
    let status = unsafe {
        native::wcsr_units_translate(
            ambiguous.seconds.into(),
            ambiguous.hours.into(),
            ambiguous.days.into(),
            field.as_mut_ptr(),
            &mut error,
        )
    };
    if status > 0 {
        return Err(library_error("wcsutrne", status, error).into());
    }
    let translated = ffi::string_from_field(&field);
    let is_ambiguous = status == native::AMBIGUOUS;
    Ok(Translation {
        // An ambiguous unit has a status of its own, translated or not.
        changed: if is_ambiguous {
            !unit
                .bytes()
                .filter(|&byte| byte != b' ')
                .eq(translated.bytes().filter(|&byte| byte != b' '))
        } else {
            status == native::TRANSLATED
        },
        ambiguous: is_ambiguous,
        unit: translated,
    })
}

/// Check a unit string for the parser and copy it into a C character array.
fn unit_field(unit: &str) -> Result<[c_char; FIELD], Error> {
    #[cfg(not(wcslib_fixes))]
    check_integers(unit)?;
    ffi::field_from_str(unit)
}

/// Refuse integers that do not fit the C int into which WCSLIB reads
/// exponents. Decimal places are not limited.
#[cfg(not(wcslib_fixes))]
fn check_integers(unit: &str) -> Result<(), Error> {
    let mut digits = 0;
    let mut previous = b' ';
    for byte in unit.bytes().take_while(|&byte| byte != b']') {
        let starts_decimals = digits == 0 && previous == b'.';
        digits = match byte {
            b'0'..=b'9' if starts_decimals => i32::MIN,
            b'0'..=b'9' => digits + 1,
            _ => 0,
        };
        if digits > 9 {
            return Err(Error::InvalidArgument("number in the unit is too long"));
        }
        previous = byte;
    }
    Ok(())
}

fn library_error(function: &'static str, status: c_int, error: ShimError) -> LibraryError {
    // SAFETY: the shim returns null or a constant string of WCSLIB.
    let fallback = unsafe { ffi::status_text(native::wcsr_units_errmsg(status)) };
    error.into_library_error(function, ErrorKind::InvalidUnit, status, &fallback)
}

/// # Safety
///
/// `text` must point to a constant NUL-terminated string.
unsafe fn static_text(text: *const c_char) -> &'static str {
    // SAFETY: guaranteed by the caller.
    unsafe { CStr::from_ptr(text) }.to_str().unwrap_or_default()
}

mod native {
    use std::ffi::{c_char, c_int};

    use crate::ffi::ShimError;

    // Results of `wcsr_units_translate` besides an error status, as in
    // `shim/units.c`.
    pub const TRANSLATED: c_int = 0;
    pub const AMBIGUOUS: c_int = -2;

    unsafe extern "C" {
        pub fn wcsr_units_errmsg(status: c_int) -> *const c_char;
        pub fn wcsr_units_dimension_name(dimension: c_int) -> *const c_char;
        pub fn wcsr_units_dimension_unit(dimension: c_int) -> *const c_char;
        pub fn wcsr_units_parse(
            unit: *const c_char,
            function: *mut c_int,
            scale: *mut f64,
            exponents: *mut f64,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_units_conversion(
            have: *const c_char,
            want: *const c_char,
            scale: *mut f64,
            offset: *mut f64,
            power: *mut f64,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_units_translate(
            seconds: c_int,
            hours: c_int,
            days: c_int,
            unit: *mut c_char,
            error: *mut ShimError,
        ) -> c_int;
    }
}
