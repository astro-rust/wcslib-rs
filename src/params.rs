//! A WCS whose keyword values can be changed. Wraps `struct wcsprm` of `wcs.h`.
//
// Accessor pattern. One line per member in a C file of src/shim/ defines the
// native getter and setter, one macro call in an impl block the safe methods:
//
//     WCSR_TEXT(wcsname)                                          // C
//     text!(#[doc = "..."] wcsname, set_wcsname, wcsr_get_wcsname, wcsr_set_wcsname);
//
// C macro (wcsr.h)      Rust macro         getter, setter
// WCSR_DOUBLE           double!            f64, f64
// WCSR_DOUBLE           optional_double!   Option<f64>, Option<f64> (UNDEFINED)
// WCSR_INT              int!               i32, i32
// WCSR_AXIS_DOUBLES     axis_doubles!      &[f64], &[f64] of naxis values
// WCSR_TEXT             text!              &str, &str
// WCSR_AXIS_TEXTS       axis_texts!        Vec<&str>, &[impl AsRef<str>]
//
// The doc attributes apply to the getter. Text setters fail on text that is
// not printable ASCII or longer than 68 characters.

use std::collections::HashSet;
use std::ffi::{c_char, c_int, c_void};
use std::fmt;
use std::ptr::{self, NonNull};

use crate::error::Error;
use crate::ffi::{self, FIELD, ShimError};
use crate::wcs::Wcs;

macro_rules! double {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        pub fn $get(&self) -> f64 {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> f64;
            }
            // SAFETY: self owns a valid struct.
            unsafe { $c_get(self.as_ptr()) }
        }

        #[doc = concat!("Set the value of [`Self::", stringify!($get), "`].")]
        ///
        /// # Errors
        ///
        /// Returns [`Error::InvalidArgument`](crate::Error::InvalidArgument)
        /// for a value that is not finite.
        pub fn $set(&mut self, value: f64) -> Result<(), crate::Error> {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, value: f64);
            }
            crate::params::keyword!($get).check_finite(&[value])?;
            // SAFETY: self owns a valid struct, borrowed exclusively.
            unsafe { $c_set(self.as_mut_ptr(), value) };
            Ok(())
        }
    };
}
#[allow(unused_imports, reason = "for the other modules with accessors")]
pub(crate) use double;

macro_rules! optional_double {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        ///
        /// `None` if the value is not given.
        pub fn $get(&self) -> Option<f64> {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> f64;
            }
            // SAFETY: self owns a valid struct.
            crate::ffi::defined(unsafe { $c_get(self.as_ptr()) })
        }

        #[doc = concat!("Set or remove the value of [`Self::", stringify!($get), "`].")]
        ///
        /// # Errors
        ///
        /// Returns [`Error::InvalidArgument`](crate::Error::InvalidArgument)
        /// for a value that is not finite.
        pub fn $set(&mut self, value: Option<f64>) -> Result<(), crate::Error> {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, value: f64);
            }
            let value = value.unwrap_or_else(crate::ffi::undefined);
            crate::params::keyword!($get).check_finite(&[value])?;
            // SAFETY: self owns a valid struct, borrowed exclusively.
            unsafe { $c_set(self.as_mut_ptr(), value) };
            Ok(())
        }
    };
}
#[allow(unused_imports, reason = "for the other modules with accessors")]
pub(crate) use optional_double;

#[allow(unused_macros, reason = "for the other modules with accessors")]
macro_rules! int {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        pub fn $get(&self) -> i32 {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> std::ffi::c_int;
            }
            // SAFETY: self owns a valid struct.
            unsafe { $c_get(self.as_ptr()) }
        }

        #[doc = concat!("Set the value of [`Self::", stringify!($get), "`].")]
        pub fn $set(&mut self, value: i32) {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, value: std::ffi::c_int);
            }
            // SAFETY: self owns a valid struct, borrowed exclusively.
            unsafe { $c_set(self.as_mut_ptr(), value) }
        }
    };
}
#[allow(unused_imports, reason = "for the other modules with accessors")]
pub(crate) use int;

macro_rules! axis_doubles {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        pub fn $get(&self) -> &[f64] {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> *const f64;
            }
            // SAFETY: the member is null or holds naxis values, which stay
            // in place and unchanged while self is borrowed.
            unsafe { crate::params::slice($c_get(self.as_ptr()), self.naxis()) }
        }

        #[doc = concat!("Set the values of [`Self::", stringify!($get), "`].")]
        ///
        /// # Errors
        ///
        /// Returns [`Error::InvalidArgument`](crate::Error::InvalidArgument)
        /// unless there is one finite value per axis.
        pub fn $set(&mut self, values: &[f64]) -> Result<(), crate::Error> {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, values: *const f64) -> std::ffi::c_int;
            }
            let keyword = crate::params::keyword!($get);
            keyword.check_count(values.len(), self.naxis())?;
            keyword.check_finite(values)?;
            // SAFETY: values has the naxis elements that the shim copies.
            crate::params::check_stored(unsafe { $c_set(self.as_mut_ptr(), values.as_ptr()) })
        }
    };
}
#[allow(unused_imports, reason = "for the other modules with accessors")]
pub(crate) use axis_doubles;

macro_rules! text {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        ///
        /// Empty if the value is not given.
        pub fn $get(&self) -> &str {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> *const std::ffi::c_char;
            }
            // SAFETY: the member is an array of FIELD characters, unchanged
            // while self is borrowed.
            let field = unsafe { crate::params::slice($c_get(self.as_ptr()), crate::ffi::FIELD) };
            crate::ffi::str_from_field(field)
        }

        #[doc = concat!("Set the value of [`Self::", stringify!($get), "`]. Empty text removes it.")]
        ///
        /// # Errors
        ///
        /// Returns [`Error::InvalidArgument`](crate::Error::InvalidArgument)
        /// for more than 68 characters or text that is not printable ASCII.
        pub fn $set(&mut self, value: &str) -> Result<(), crate::Error> {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, field: *const std::ffi::c_char);
            }
            let field = crate::params::keyword!($get).field(value)?;
            // SAFETY: field has the FIELD characters that the shim copies.
            unsafe { $c_set(self.as_mut_ptr(), field.as_ptr()) };
            Ok(())
        }
    };
}
#[allow(unused_imports, reason = "for the other modules with accessors")]
pub(crate) use text;

macro_rules! axis_texts {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        ///
        /// Empty text means that the value is not given.
        pub fn $get(&self) -> Vec<&str> {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> *const std::ffi::c_char;
            }
            // SAFETY: the member is null or holds naxis arrays of FIELD
            // characters, unchanged while self is borrowed.
            let fields = unsafe {
                crate::params::slice($c_get(self.as_ptr()), self.naxis() * crate::ffi::FIELD)
            };
            fields
                .chunks_exact(crate::ffi::FIELD)
                .map(crate::ffi::str_from_field)
                .collect()
        }

        #[doc = concat!("Set the values of [`Self::", stringify!($get), "`].")]
        ///
        /// # Errors
        ///
        /// Returns [`Error::InvalidArgument`](crate::Error::InvalidArgument)
        /// unless there is one value per axis, each of at most 68 printable
        /// ASCII characters.
        pub fn $set(&mut self, values: &[impl AsRef<str>]) -> Result<(), crate::Error> {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, fields: *const std::ffi::c_char) -> std::ffi::c_int;
            }
            let keyword = crate::params::keyword!($get);
            keyword.check_count(values.len(), self.naxis())?;
            let fields = values
                .iter()
                .map(|value| keyword.field(value.as_ref()))
                .collect::<Result<Vec<_>, _>>()?;
            // SAFETY: fields has the naxis arrays that the shim copies.
            crate::params::check_stored(unsafe { $c_set(self.as_mut_ptr(), fields.as_ptr().cast()) })
        }
    };
}
#[allow(unused_imports, reason = "for the other modules with accessors")]
pub(crate) use axis_texts;

/// Slice of a struct member that can be null.
///
/// # Safety
///
/// A non-null `data` must hold `len` values that live and stay unchanged for
/// the returned lifetime.
pub(crate) unsafe fn slice<'a, T>(data: *const T, len: usize) -> &'a [T] {
    if data.is_null() {
        &[]
    } else {
        // SAFETY: guaranteed by the caller.
        unsafe { std::slice::from_raw_parts(data, len) }
    }
}

pub(crate) fn check_count(actual: usize, expected: usize) -> Result<(), Error> {
    check(
        actual == expected,
        "the number of values does not match the number of axes",
    )
}

pub(crate) fn check(valid: bool, message: &'static str) -> Result<(), Error> {
    if valid {
        Ok(())
    } else {
        Err(Error::InvalidArgument(message))
    }
}

/// Checks of a setter, with messages that name the keyword. See `keyword!`.
pub(crate) struct Keyword {
    pub(crate) count: &'static str,
    pub(crate) finite: &'static str,
    pub(crate) text: &'static str,
}

/// The [`Keyword`] with the name of its getter.
macro_rules! keyword {
    ($name:ident) => {
        crate::params::keyword!($name, "one value per axis")
    };
    ($name:ident, $count:literal) => {
        crate::params::Keyword {
            count: concat!("`", stringify!($name), "` needs ", $count),
            finite: concat!("`", stringify!($name), "` needs finite values"),
            text: concat!(
                "`",
                stringify!($name),
                "` needs text of at most 68 printable ASCII characters"
            ),
        }
    };
}
pub(crate) use keyword;

impl Keyword {
    pub(crate) fn check_count(&self, actual: usize, expected: usize) -> Result<(), Error> {
        check(actual == expected, self.count)
    }

    pub(crate) fn check_finite(&self, values: &[f64]) -> Result<(), Error> {
        check(values.iter().all(|value| value.is_finite()), self.finite)
    }

    pub(crate) fn field(&self, text: &str) -> Result<[c_char; FIELD], Error> {
        ffi::field_from_str(text).map_err(|_| Error::InvalidArgument(self.text))
    }
}

/// Error for the nonzero status of a setter whose member is null.
pub(crate) fn check_stored(status: c_int) -> Result<(), Error> {
    if status == 0 {
        Ok(())
    } else {
        Err(Error::InvalidArgument(
            "this WCS has no storage for the values of this keyword",
        ))
    }
}

/// The form in which the linear transformation is given.
///
/// See `altlin` in `wcs.h`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum MatrixForm {
    /// `PCi_j` and `CDELTi`, the default.
    #[default]
    Pc,
    /// `CDi_j`. `CDELTi` is ignored.
    Cd,
    /// `CROTAi` and `CDELTi`, the older AIPS convention.
    Crota,
}

/// A numeric projection or coordinate parameter `PVi_m`. Wraps `struct pvcard`.
#[derive(Debug, Clone, Copy, PartialEq)]
#[doc(alias = "pvcard")]
pub struct PvCard {
    /// FITS axis number `i`, counted from 1. Zero stands for the latitude axis.
    pub axis: usize,
    /// Parameter number `m`, at most 99.
    pub index: usize,
    /// Parameter value.
    pub value: f64,
}

/// A text coordinate parameter `PSi_m`. Wraps `struct pscard`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[doc(alias = "pscard")]
pub struct PsCard {
    /// FITS axis number `i`, counted from 1.
    pub axis: usize,
    /// Parameter number `m`, at most 99.
    pub index: usize,
    /// Parameter value, at most 68 printable ASCII characters.
    pub value: String,
}

/// The keyword values of a WCS, before setup. Wraps `struct wcsprm`.
///
/// Parse a header or start from [`WcsParams::new`], change the values, then
/// call [`WcsParams::set`] to get a [`Wcs`] that transforms coordinates.
/// [`Wcs::builder`] is shorter for a new WCS with the common keywords.
///
/// ```
/// use wcslib_rust::{PixelOrigin, WcsParams};
///
/// # fn main() -> Result<(), wcslib_rust::Error> {
/// let mut params = WcsParams::new(2)?;
/// params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
/// params.set_crpix(&[1.0, 1.0])?;
/// params.set_crval(&[83.0, 22.0])?;
/// params.set_cdelt(&[-0.025, 0.025])?;
/// let wcs = params.set()?;
/// let world = wcs.pixel_to_world(&[0.0, 0.0], PixelOrigin::ZeroBased)?;
/// assert_eq!(world.status, [0]);
/// assert!((world.coords[0] - 83.0).abs() < 1e-10);
/// assert!((world.coords[1] - 22.0).abs() < 1e-10);
/// # Ok(())
/// # }
/// ```
#[doc(alias = "wcsprm")]
pub struct WcsParams {
    native: NonNull<c_void>,
}

// SAFETY: the value owns its struct, which has no tie to a thread.
unsafe impl Send for WcsParams {}

impl WcsParams {
    /// Create a WCS with default values for `naxis` axes. Wraps `wcsinit`.
    ///
    /// The defaults describe linear axes with a unit matrix, `CRPIX = 0`,
    /// `CRVAL = 0` and `CDELT = 1`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless `naxis` is between 1 and
    /// WCSLIB's limit of 31, or an error if WCSLIB cannot allocate.
    #[doc(alias = "wcsinit")]
    pub fn new(naxis: usize) -> Result<Self, Error> {
        ffi::init()?;
        // SAFETY: the shim returns a constant.
        let limit = unsafe { native::wcsr_max_axes() };
        let count = c_int::try_from(naxis)
            .ok()
            .filter(|count| (1..=limit).contains(count))
            .ok_or(Error::InvalidArgument(
                "the number of axes is outside the range of WCSLIB",
            ))?;
        let mut output = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: both pointers refer to local values.
        let status = unsafe { native::wcsr_new(count, &mut output, &mut error) };
        Self::adopt("wcsinit", status, output, error)
    }

    /// Deep copy of a struct, which the caller keeps. Wraps `wcssub`.
    ///
    /// # Safety
    ///
    /// `source` must point to an initialized `struct wcsprm`.
    pub(crate) unsafe fn copy_from_ptr(source: *const c_void) -> Result<Self, Error> {
        let mut output = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: the caller guarantees source, the others are local values.
        let status = unsafe { native::wcsr_copy(source, &mut output, &mut error) };
        Self::adopt("wcssub", status, output, error)
    }

    fn adopt(
        function: &'static str,
        status: c_int,
        output: *mut c_void,
        error: ShimError,
    ) -> Result<Self, Error> {
        match status {
            0 => NonNull::new(output)
                .map(|native| Self { native })
                .ok_or(Error::Allocation),
            native::NO_MEMORY => Err(Error::Allocation),
            _ => Err(ffi::wcs_error(function, status, error)),
        }
    }

    /// Take ownership of a struct allocated by the shim.
    ///
    /// # Safety
    ///
    /// `native` must point to a heap-allocated, initialized `struct wcsprm`
    /// that is not set up, and nothing else may own it. `wcsr_free` in
    /// `shim/wcs.c` releases it.
    #[allow(dead_code, reason = "for modules whose shim returns a new struct")]
    pub(crate) unsafe fn from_ptr(native: NonNull<c_void>) -> Self {
        Self { native }
    }

    /// The `struct wcsprm`, valid while `self` is borrowed.
    pub(crate) fn as_ptr(&self) -> *const c_void {
        self.native.as_ptr()
    }

    /// The `struct wcsprm` for changes, valid while `self` is borrowed.
    pub(crate) fn as_mut_ptr(&mut self) -> *mut c_void {
        self.native.as_ptr()
    }

    /// Copy the keyword values, tables and distortions. Wraps `wcssub`.
    ///
    /// [`Clone`] does the same and panics if there is no memory for the copy.
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate the copy.
    #[doc(alias = "wcssub")]
    #[doc(alias = "wcscopy")]
    pub fn try_clone(&self) -> Result<Self, Error> {
        // SAFETY: self owns an initialized struct.
        unsafe { Self::copy_from_ptr(self.as_ptr()) }
    }

    /// Check the values, derive the transformation and return the usable WCS.
    /// Wraps `wcsset`.
    ///
    /// WCSLIB normalizes the values in this step, see [`Wcs`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] with WCSLIB's message for inconsistent or
    /// invalid values, and [`Error::UnsupportedHeader`] for `-TAB` axes
    /// without lookup tables and other conventions that this crate does not
    /// support.
    #[doc(alias = "wcsset")]
    pub fn set(mut self) -> Result<Wcs, Error> {
        self.check_conventions()?;
        crate::tabular::check_tables(&self)?;
        let mut error = ShimError::new();
        // SAFETY: self owns an initialized struct, error is a local value.
        let status = unsafe { native::wcsr_set(self.as_mut_ptr(), &mut error) };
        if status != 0 {
            return Err(ffi::wcs_error("wcsset", status, error));
        }
        Ok(Wcs::from_set_params(self))
    }

    /// Refuse values that `wcsset` would not treat as documented.
    ///
    /// Call this before any WCSLIB function that sets up the struct.
    pub(crate) fn check_conventions(&self) -> Result<(), Error> {
        for ctype in self.ctype() {
            let code = ctype.get(4..8);
            if code == Some("-TAB") && self.table_count() == 0 {
                return Err(Error::UnsupportedHeader("tabular coordinates"));
            }
            #[cfg(not(wcslib_fixes))]
            {
                if crate::header::names_distortion(ctype) {
                    return Err(Error::UnsupportedHeader("image distortions"));
                }
                if ctype.get(4..9) == Some("-----") {
                    return Err(Error::UnsupportedHeader("distortion code of a linear axis"));
                }
                if matches!(code, Some("-LOG" | "-TAB"))
                    && ["FREQ", "VELO", "FELO"].contains(&&ctype[..4])
                    && self.velref() != 0
                {
                    return Err(Error::UnsupportedHeader(
                        "VELREF for a logarithmic or tabular axis",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Mark the struct as changed, so that the next setup is complete.
    pub(crate) fn unset(&mut self) {
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_unset(self.as_mut_ptr()) }
    }

    /// Number of pixel and world axes.
    #[doc(alias = "WCSAXES")]
    pub fn naxis(&self) -> usize {
        // SAFETY: self owns an initialized struct.
        let naxis = unsafe { native::wcsr_get_naxis(self.as_ptr()) };
        usize::try_from(naxis).unwrap_or(0)
    }

    /// Number of coordinate lookup tables.
    pub(crate) fn table_count(&self) -> usize {
        // SAFETY: self owns an initialized struct.
        let count = unsafe { native::wcsr_get_ntab(self.as_ptr()) };
        usize::try_from(count).unwrap_or(0)
    }

    /// Whether the linear transformation includes a distortion.
    pub(crate) fn has_distortion(&self) -> bool {
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_has_distortion(self.as_ptr()) != 0 }
    }

    axis_doubles!(
        /// Pixel coordinates of the reference point, `CRPIXj`, counted from 1.
        #[doc(alias = "CRPIX")]
        crpix,
        set_crpix,
        wcsr_get_crpix,
        wcsr_set_crpix
    );
    axis_doubles!(
        /// World coordinate increments `CDELTi`.
        #[doc(alias = "CDELT")]
        cdelt,
        set_cdelt,
        wcsr_get_cdelt,
        wcsr_set_cdelt
    );
    axis_doubles!(
        /// World coordinates of the reference point, `CRVALi`.
        #[doc(alias = "CRVAL")]
        crval,
        set_crval,
        wcsr_get_crval,
        wcsr_set_crval
    );
    axis_texts!(
        /// Units `CUNITi` of `CRVALi`, `CDELTi` and `CDi_j`.
        #[doc(alias = "CUNIT")]
        cunit,
        set_cunit,
        wcsr_get_cunit,
        wcsr_set_cunit
    );
    axis_texts!(
        /// Axis types `CTYPEi`.
        #[doc(alias = "CTYPE")]
        ctype,
        set_ctype,
        wcsr_get_ctype,
        wcsr_set_ctype
    );
    optional_double!(
        /// Native longitude of the celestial pole in degrees, `LONPOLE`.
        #[doc(alias = "LONPOLE")]
        lonpole,
        set_lonpole,
        wcsr_get_lonpole,
        wcsr_set_lonpole
    );
    double!(
        /// Native latitude of the celestial pole in degrees, `LATPOLE`.
        ///
        /// The default is 90. WCSLIB uses the value to choose between two
        /// solutions, so it can be outside the range of a latitude.
        #[doc(alias = "LATPOLE")]
        latpole,
        set_latpole,
        wcsr_get_latpole,
        wcsr_set_latpole
    );
    double!(
        /// Rest frequency in Hz, `RESTFRQ`. Zero if it is not given.
        #[doc(alias = "RESTFRQ")]
        restfrq,
        set_restfrq,
        wcsr_get_restfrq,
        wcsr_set_restfrq
    );
    double!(
        /// Rest wavelength in vacuum in m, `RESTWAV`. Zero if it is not given.
        #[doc(alias = "RESTWAV")]
        restwav,
        set_restwav,
        wcsr_get_restwav,
        wcsr_set_restwav
    );
    /// AIPS velocity code `VELREF`. Zero if it is not given.
    #[doc(alias = "VELREF")]
    pub fn velref(&self) -> i32 {
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_get_velref(self.as_ptr()) }
    }

    /// Set the value of [`Self::velref`].
    ///
    /// The code is a reference frame from 0 to 7, plus 256 for a radio
    /// velocity. See `spcaips` in `spc.h`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for any other value.
    pub fn set_velref(&mut self, value: i32) -> Result<(), Error> {
        if !crate::header::is_velref(value) {
            return Err(Error::InvalidArgument(
                "VELREF is not a code of the AIPS convention",
            ));
        }
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_set_velref(self.as_mut_ptr(), value) };
        Ok(())
    }

    text!(
        /// Name of this coordinate representation, `WCSNAME`.
        #[doc(alias = "WCSNAME")]
        wcsname,
        set_wcsname,
        wcsr_get_wcsname,
        wcsr_set_wcsname
    );
    text!(
        /// Celestial reference system, `RADESYS`.
        #[doc(alias = "RADESYS")]
        radesys,
        set_radesys,
        wcsr_get_radesys,
        wcsr_set_radesys
    );
    optional_double!(
        /// Equinox of the celestial reference system in years, `EQUINOX`.
        #[doc(alias = "EQUINOX")]
        equinox,
        set_equinox,
        wcsr_get_equinox,
        wcsr_set_equinox
    );
    text!(
        /// Spectral reference frame, `SPECSYS`.
        #[doc(alias = "SPECSYS")]
        specsys,
        set_specsys,
        wcsr_get_specsys,
        wcsr_set_specsys
    );

    /// Key of an alternate representation, `'A'` to `'Z'`, or a space for the
    /// primary one.
    #[doc(alias = "alt")]
    pub fn alternate_key(&self) -> char {
        // SAFETY: self owns an initialized struct.
        match u8::try_from(unsafe { native::wcsr_get_alt(self.as_ptr()) }) {
            Ok(key @ b'A'..=b'Z') => char::from(key),
            _ => ' ',
        }
    }

    /// Set the key of the representation.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidWcsKey`] unless `key` is a space or an
    /// uppercase ASCII letter.
    pub fn set_alternate_key(&mut self, key: char) -> Result<(), Error> {
        crate::header::check_key(key)?;
        // SAFETY: self owns an initialized struct and key is ASCII.
        unsafe { native::wcsr_set_alt(self.as_mut_ptr(), key as c_int) };
        Ok(())
    }

    /// The form that [`Self::set`] uses for the linear transformation.
    #[doc(alias = "altlin")]
    pub fn matrix_form(&self) -> MatrixForm {
        let altlin = self.altlin();
        if altlin & native::PC != 0 {
            MatrixForm::Pc
        } else if altlin & native::CD != 0 {
            MatrixForm::Cd
        } else if altlin & native::CROTA != 0 {
            MatrixForm::Crota
        } else {
            MatrixForm::Pc
        }
    }

    fn altlin(&self) -> c_int {
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_get_altlin(self.as_ptr()) }
    }

    /// The matrix `PCi_j` in row-major order, `naxis * naxis` values.
    ///
    /// Before [`Self::set`] it is the unit matrix if the header uses another
    /// form. Afterwards it is the matrix in use.
    #[doc(alias = "PC")]
    pub fn pc(&self) -> &[f64] {
        // SAFETY: the member holds naxis * naxis values, unchanged while
        // self is borrowed.
        unsafe { slice(native::wcsr_get_pc(self.as_ptr()), self.naxis().pow(2)) }
    }

    /// Set the matrix `PCi_j` in row-major order and use it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless there are `naxis * naxis`
    /// finite values.
    pub fn set_pc(&mut self, matrix: &[f64]) -> Result<(), Error> {
        let keyword = keyword!(pc, "naxis * naxis values");
        keyword.check_count(matrix.len(), self.naxis().pow(2))?;
        keyword.check_finite(matrix)?;
        // SAFETY: matrix has the values that the shim copies.
        check_stored(unsafe { native::wcsr_set_pc(self.as_mut_ptr(), matrix.as_ptr()) })?;
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_set_altlin(self.as_mut_ptr(), native::PC) };
        Ok(())
    }

    /// The matrix `CDi_j` in row-major order, if given.
    #[doc(alias = "CD")]
    pub fn cd(&self) -> Option<&[f64]> {
        // SAFETY: as in pc.
        let cd = unsafe { slice(native::wcsr_get_cd(self.as_ptr()), self.naxis().pow(2)) };
        (self.altlin() & native::CD != 0).then_some(cd)
    }

    /// Set the matrix `CDi_j` in row-major order and use it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless there are `naxis * naxis`
    /// finite values.
    pub fn set_cd(&mut self, matrix: &[f64]) -> Result<(), Error> {
        let keyword = keyword!(cd, "naxis * naxis values");
        keyword.check_count(matrix.len(), self.naxis().pow(2))?;
        keyword.check_finite(matrix)?;
        // SAFETY: matrix has the values that the shim copies.
        check_stored(unsafe { native::wcsr_set_cd(self.as_mut_ptr(), matrix.as_ptr()) })?;
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_set_altlin(self.as_mut_ptr(), native::CD) };
        Ok(())
    }

    /// The rotation angles `CROTAi` in degrees, if given.
    ///
    /// WCSLIB uses only the angle of the latitude axis.
    #[doc(alias = "CROTA")]
    pub fn crota(&self) -> Option<&[f64]> {
        // SAFETY: the member is null or holds naxis values, unchanged while
        // self is borrowed.
        let crota = unsafe { slice(native::wcsr_get_crota(self.as_ptr()), self.naxis()) };
        (self.altlin() & native::CROTA != 0).then_some(crota)
    }

    /// Set the rotation angles `CROTAi` in degrees and use them with `CDELTi`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless there is one finite value
    /// per axis.
    pub fn set_crota(&mut self, angles: &[f64]) -> Result<(), Error> {
        keyword!(crota).check_count(angles.len(), self.naxis())?;
        keyword!(crota).check_finite(angles)?;
        // SAFETY: angles has the values that the shim copies.
        check_stored(unsafe { native::wcsr_set_crota(self.as_mut_ptr(), angles.as_ptr()) })?;
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_set_altlin(self.as_mut_ptr(), native::CROTA) };
        Ok(())
    }

    /// The parameters `PVi_m`.
    #[doc(alias = "PV")]
    pub fn pv(&self) -> Vec<PvCard> {
        // SAFETY: self owns an initialized struct.
        let count = unsafe { native::wcsr_get_npv(self.as_ptr()) };
        (0..count)
            .map(|position| {
                let (mut axis, mut index, mut value) = (0, 0, 0.0);
                // SAFETY: position is below the number of cards.
                unsafe {
                    native::wcsr_get_pv(self.as_ptr(), position, &mut axis, &mut index, &mut value);
                }
                PvCard {
                    axis: usize::try_from(axis).unwrap_or(0),
                    index: usize::try_from(index).unwrap_or(0),
                    value,
                }
            })
            .collect()
    }

    /// Replace all parameters `PVi_m`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if an axis number is larger than
    /// `naxis`, a parameter number is larger than 99 or given twice for an
    /// axis, or a value is not finite, and
    /// [`Error::Allocation`] without memory. The old cards stay in both cases.
    pub fn set_pv(&mut self, cards: &[PvCard]) -> Result<(), Error> {
        for card in cards {
            check(
                card.axis <= self.naxis(),
                "`pv` for an axis that does not exist",
            )?;
            check(card.index <= MAX_PARAMETER, "`pv` with a number above 99")?;
            keyword!(pv).check_finite(&[card.value])?;
        }
        check(
            is_unique(cards.iter().map(|card| (card.axis, card.index))),
            "`pv` gives a parameter twice",
        )?;
        // SAFETY: self owns an initialized struct.
        if unsafe { native::wcsr_resize_pv(self.as_mut_ptr(), card_count(cards.len())?) } != 0 {
            return Err(Error::Allocation);
        }
        for (position, card) in (0..).zip(cards) {
            let (axis, index) = (card.axis as c_int, card.index as c_int);
            // SAFETY: position is below the number of cards just allocated.
            unsafe { native::wcsr_set_pv(self.as_mut_ptr(), position, axis, index, card.value) };
        }
        Ok(())
    }

    /// The parameters `PSi_m`.
    #[doc(alias = "PS")]
    pub fn ps(&self) -> Vec<PsCard> {
        // SAFETY: self owns an initialized struct.
        let count = unsafe { native::wcsr_get_nps(self.as_ptr()) };
        (0..count)
            .map(|position| {
                let (mut axis, mut index) = (0, 0);
                // SAFETY: position is below the number of cards, and the
                // value is an array of FIELD characters.
                let field = unsafe {
                    slice(
                        native::wcsr_get_ps(self.as_ptr(), position, &mut axis, &mut index),
                        FIELD,
                    )
                };
                PsCard {
                    axis: usize::try_from(axis).unwrap_or(0),
                    index: usize::try_from(index).unwrap_or(0),
                    value: ffi::string_from_field(field),
                }
            })
            .collect()
    }

    /// Replace all parameters `PSi_m`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if an axis number is not between 1
    /// and `naxis`, a parameter number is larger than 99 or given twice for an
    /// axis, or a value is not a FITS keyvalue, and [`Error::Allocation`]
    /// without memory. The old cards stay in both cases.
    pub fn set_ps(&mut self, cards: &[PsCard]) -> Result<(), Error> {
        for card in cards {
            check(
                (1..=self.naxis()).contains(&card.axis),
                "`ps` for an axis that does not exist",
            )?;
            check(card.index <= MAX_PARAMETER, "`ps` with a number above 99")?;
        }
        check(
            is_unique(cards.iter().map(|card| (card.axis, card.index))),
            "`ps` gives a parameter twice",
        )?;
        let fields = cards
            .iter()
            .map(|card| keyword!(ps).field(&card.value))
            .collect::<Result<Vec<_>, _>>()?;
        // SAFETY: self owns an initialized struct.
        if unsafe { native::wcsr_resize_ps(self.as_mut_ptr(), card_count(cards.len())?) } != 0 {
            return Err(Error::Allocation);
        }
        for ((position, card), field) in (0..).zip(cards).zip(&fields) {
            let (axis, index) = (card.axis as c_int, card.index as c_int);
            // SAFETY: position is below the number of cards just allocated,
            // and field has the FIELD characters that the shim copies.
            unsafe {
                native::wcsr_set_ps(self.as_mut_ptr(), position, axis, index, field.as_ptr());
            }
        }
        Ok(())
    }
}

/// Largest parameter number of `PVi_m` and `PSi_m`.
const MAX_PARAMETER: usize = 99;

/// Whether no axis has the same parameter number twice.
fn is_unique(numbers: impl Iterator<Item = (usize, usize)>) -> bool {
    let mut seen = HashSet::new();
    numbers.into_iter().all(|number| seen.insert(number))
}

fn card_count(count: usize) -> Result<c_int, Error> {
    c_int::try_from(count).map_err(|_| Error::InvalidArgument("too many parameters"))
}

impl Clone for WcsParams {
    /// Deep copy, see [`WcsParams::try_clone`].
    ///
    /// # Panics
    ///
    /// Panics if WCSLIB cannot allocate the copy, the only reason to fail.
    fn clone(&self) -> Self {
        self.try_clone()
            .unwrap_or_else(|error| panic!("could not copy the WCS: {error}"))
    }
}

impl Drop for WcsParams {
    fn drop(&mut self) {
        // SAFETY: self is the only owner of the struct.
        unsafe { native::wcsr_free(self.as_mut_ptr()) }
    }
}

impl fmt::Debug for WcsParams {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WcsParams")
            .field("naxis", &self.naxis())
            .field("ctype", &self.ctype())
            .field("cunit", &self.cunit())
            .field("crpix", &self.crpix())
            .field("crval", &self.crval())
            .field("cdelt", &self.cdelt())
            .field("matrix_form", &self.matrix_form())
            .finish_non_exhaustive()
    }
}

mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    use crate::ffi::ShimError;

    /// Status of the shim if it could not allocate.
    pub const NO_MEMORY: c_int = -1;

    // Bits of altlin, fixed by the documentation in wcs.h.
    pub const PC: c_int = 1;
    pub const CD: c_int = 2;
    pub const CROTA: c_int = 4;

    unsafe extern "C" {
        pub fn wcsr_max_axes() -> c_int;
        pub fn wcsr_new(naxis: c_int, output: *mut *mut c_void, error: *mut ShimError) -> c_int;
        pub fn wcsr_copy(
            source: *const c_void,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_free(wcs: *mut c_void);
        pub fn wcsr_set(wcs: *mut c_void, error: *mut ShimError) -> c_int;
        pub fn wcsr_unset(wcs: *mut c_void);
        pub fn wcsr_get_naxis(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_ntab(wcs: *const c_void) -> c_int;
        pub fn wcsr_has_distortion(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_alt(wcs: *const c_void) -> c_int;
        pub fn wcsr_set_alt(wcs: *mut c_void, key: c_int);
        pub fn wcsr_get_altlin(wcs: *const c_void) -> c_int;
        pub fn wcsr_set_altlin(wcs: *mut c_void, value: c_int);
        pub fn wcsr_get_pc(wcs: *const c_void) -> *const c_double;
        pub fn wcsr_set_pc(wcs: *mut c_void, values: *const c_double) -> c_int;
        pub fn wcsr_get_cd(wcs: *const c_void) -> *const c_double;
        pub fn wcsr_set_cd(wcs: *mut c_void, values: *const c_double) -> c_int;
        pub fn wcsr_get_crota(wcs: *const c_void) -> *const c_double;
        pub fn wcsr_set_crota(wcs: *mut c_void, values: *const c_double) -> c_int;
        pub fn wcsr_get_velref(wcs: *const c_void) -> c_int;
        pub fn wcsr_set_velref(wcs: *mut c_void, value: c_int);
        pub fn wcsr_get_npv(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_nps(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_pv(
            wcs: *const c_void,
            position: c_int,
            axis: *mut c_int,
            index: *mut c_int,
            value: *mut c_double,
        );
        pub fn wcsr_get_ps(
            wcs: *const c_void,
            position: c_int,
            axis: *mut c_int,
            index: *mut c_int,
        ) -> *const c_char;
        pub fn wcsr_resize_pv(wcs: *mut c_void, count: c_int) -> c_int;
        pub fn wcsr_resize_ps(wcs: *mut c_void, count: c_int) -> c_int;
        pub fn wcsr_set_pv(
            wcs: *mut c_void,
            position: c_int,
            axis: c_int,
            index: c_int,
            value: c_double,
        );
        pub fn wcsr_set_ps(
            wcs: *mut c_void,
            position: c_int,
            axis: c_int,
            index: c_int,
            field: *const c_char,
        );
    }
}
