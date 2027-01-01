//! Types for the keywords of a WCS. Wraps members of `struct wcsprm` in `wcs.h`.
//!
//! [`WcsParams`] has a getter and a setter for each keyword of the
//! transformation, such as [`crval`](WcsParams::crval). [`PvCard`], [`PsCard`]
//! and [`MatrixForm`] are the types that they use. Keywords that describe a WCS
//! without changing its transformation come in groups:
//!
//! | Keywords | Read | Change |
//! | --- | --- | --- |
//! | Names, errors and phases per axis | [`WcsParams::cname`] and others | [`WcsParams::set_cname`] and others |
//! | Time | [`WcsParams::time_keywords`] | [`WcsParams::set_time_keywords`] |
//! | Observer | [`WcsParams::observer_keywords`] | [`WcsParams::set_observer_keywords`] |
//! | Spectral frame | [`WcsParams::spectral_frame_keywords`] | [`WcsParams::set_spectral_frame_keywords`] |
//! | Sun and planets | [`WcsParams::aux_keywords`] | [`WcsParams::set_aux_keywords`] |
//!
//! Each group is a plain struct with one field per FITS keyword. A number
//! that is not given is `None`, a text that is not given is empty. WCSLIB
//! stores these values and does not check their consistency.
//!
//! Everywhere in this crate, indices count from 0. Fields named `fits_axis` are
//! axis numbers as they stand in a keyword, and count from 1. So do rows and
//! columns of a FITS table.
//!
//! ```
//! use wcslib::keywords::TimeKeywords;
//! use wcslib::WcsParams;
//!
//! # fn main() -> Result<(), wcslib::Error> {
//! let mut params = WcsParams::new(2)?;
//! params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
//! params.set_cname(&["Right ascension", "Declination"])?;
//! params.set_time_keywords(&TimeKeywords {
//!     timesys: "UTC".into(),
//!     dateobs: "2026-12-31T23:00:00".into(),
//!     mjdobs: Some(61_405.958_333_333_336),
//!     ..TimeKeywords::default()
//! })?;
//!
//! // Change one keyword of a group.
//! let mut observer = params.observer_keywords();
//! observer.obsgeo_h = Some(411.793);
//! params.set_observer_keywords(&observer)?;
//!
//! let wcs = params.into_wcs()?;
//! assert_eq!(wcs.cname(), ["Right ascension", "Declination"]);
//! assert_eq!(wcs.time_keywords().dateobs, "2026-12-31T23:00:00");
//! assert_eq!(wcs.time_keywords().mjdend, None);
//! assert_eq!(wcs.observer_keywords().obsgeo_h, Some(411.793));
//! # Ok(())
//! # }
//! ```

use std::ffi::{c_char, c_int};

use crate::error::Error;
use crate::ffi::{self, FIELD, WCS};
use crate::params::{Keyword, WcsParams, axis_texts, check_count, check_stored, keyword, slice};

/// The form in which the linear transformation is given.
///
/// In a header with both `PCi_j` and `CDi_j`, WCSLIB uses `PCi_j` with
/// `CDELTi` and ignores `CDi_j`. See `altlin` in `wcs.h`.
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
    pub fits_axis: usize,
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
    pub fits_axis: usize,
    /// Parameter number `m`, at most 99.
    pub index: usize,
    /// Parameter value, at most 68 printable ASCII characters.
    pub value: String,
}

/// Largest number of columns of a FITS table.
const MAX_COLUMN: usize = 999;

/// As `axis_doubles!` with `Option<f64>` for each axis.
macro_rules! axis_optional_doubles {
    ($(#[$doc:meta])* $get:ident, $set:ident, $c_get:ident, $c_set:ident) => {
        $(#[$doc])*
        ///
        /// One element per axis, `None` if the value is not given.
        #[must_use]
        pub fn $get(&self) -> Vec<Option<f64>> {
            unsafe extern "C" {
                fn $c_get(wcs: *const std::ffi::c_void) -> *const f64;
            }
            // SAFETY: the member is null or holds naxis values, unchanged
            // while self is borrowed.
            let values = unsafe { slice($c_get(self.as_ptr()), self.naxis()) };
            values.iter().copied().map(ffi::defined).collect()
        }

        #[doc = concat!("Set or remove the values of [`Self::", stringify!($get), "`].")]
        ///
        /// # Errors
        ///
        /// Returns [`Error::InvalidArgument`] unless there is one element per
        /// axis, `None` or finite.
        pub fn $set(&mut self, values: &[Option<f64>]) -> Result<(), Error> {
            unsafe extern "C" {
                fn $c_set(wcs: *mut std::ffi::c_void, values: *const f64) -> c_int;
            }
            let values: Vec<f64> = values
                .iter()
                .map(|value| value.unwrap_or_else(ffi::undefined))
                .collect();
            keyword!($get).check_count(values.len(), self.naxis())?;
            keyword!($get).check_finite(&values)?;
            // SAFETY: values has the naxis elements that the shim copies.
            check_stored(unsafe { $c_set(self.as_mut_ptr(), values.as_ptr()) })
        }
    };
}

/// A value of a keyword group: what the shim passes for it, and the checked
/// form to write.
trait Value: Sized {
    type Raw;
    type Checked;
    /// # Safety
    ///
    /// `raw` must come from the getter of a `wcsprm` member of this type.
    unsafe fn from_raw(raw: Self::Raw) -> Self;
    fn check(&self, keyword: Keyword) -> Result<Self::Checked, Error>;
    /// The argument for the setter, valid while `checked` is.
    fn to_raw(checked: &Self::Checked) -> Self::Raw;
}

impl Value for Option<f64> {
    type Raw = f64;
    type Checked = f64;

    unsafe fn from_raw(raw: f64) -> Self {
        ffi::defined(raw)
    }

    fn check(&self, keyword: Keyword) -> Result<f64, Error> {
        let value = self.unwrap_or_else(ffi::undefined);
        keyword.check_finite(&[value])?;
        Ok(value)
    }

    fn to_raw(checked: &f64) -> f64 {
        *checked
    }
}

impl Value for String {
    type Raw = *const c_char;
    type Checked = [c_char; FIELD];

    unsafe fn from_raw(raw: *const c_char) -> Self {
        // SAFETY: text members are arrays of FIELD characters.
        ffi::string_from_field(unsafe { slice(raw, FIELD) })
    }

    fn check(&self, keyword: Keyword) -> Result<[c_char; FIELD], Error> {
        keyword.field(self)
    }

    fn to_raw(checked: &[c_char; FIELD]) -> *const c_char {
        checked.as_ptr()
    }
}

/// Define a struct of keyword values with one shim getter and setter each.
macro_rules! keyword_group {
    (
        $(#[$meta:meta])*
        pub struct $name:ident {
            $(
                $(#[$doc:meta])*
                pub $field:ident: $type:ty = $c_get:ident, $c_set:ident;
            )*
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, PartialEq, Default)]
        pub struct $name {
            $($(#[$doc])* pub $field: $type,)*
        }

        impl $name {
            fn read(params: &WcsParams) -> Self {
                unsafe extern "C" {
                    $(fn $c_get(wcs: *const std::ffi::c_void) -> <$type as Value>::Raw;)*
                }
                Self {
                    // SAFETY: params owns a valid struct, and each getter
                    // returns the raw form of its member.
                    $($field: unsafe { Value::from_raw($c_get(params.as_ptr())) },)*
                }
            }

            /// Write all values, or none if one is invalid. `prepare` runs
            /// between the checks and the first change.
            fn write(
                &self,
                params: &mut WcsParams,
                prepare: impl FnOnce(&mut WcsParams) -> Result<(), Error>,
            ) -> Result<(), Error> {
                unsafe extern "C" {
                    $(fn $c_set(wcs: *mut std::ffi::c_void, value: <$type as Value>::Raw);)*
                }
                $(let $field = self.$field.check(keyword!($field))?;)*
                prepare(params)?;
                // SAFETY: params owns a valid struct, borrowed exclusively.
                // Text arguments point to the FIELD characters that the shim
                // copies.
                unsafe {
                    $($c_set(params.as_mut_ptr(), <$type as Value>::to_raw(&$field));)*
                }
                Ok(())
            }
        }
    };
}

keyword_group! {
    /// Time keywords of the FITS time standard (WCS Paper VII).
    ///
    /// Durations and times relative to the reference time are in units of
    /// `timeunit`, which is seconds if it is not given. Dates are ISO 8601
    /// text such as `2026-12-31T23:00:00`.
    pub struct TimeKeywords {
        /// Time scale such as `UTC` or `TT`, `TIMESYS`.
        #[doc(alias = "TIMESYS")]
        pub timesys: String = wcsr_get_timesys, wcsr_set_timesys;
        /// Location where the time is valid, `TREFPOS`.
        #[doc(alias = "TREFPOS")]
        pub trefpos: String = wcsr_get_trefpos, wcsr_set_trefpos;
        /// Reference direction for path length delays, `TREFDIR`.
        #[doc(alias = "TREFDIR")]
        pub trefdir: String = wcsr_get_trefdir, wcsr_set_trefdir;
        /// Solar System ephemeris for path length delays, `PLEPHEM`.
        #[doc(alias = "PLEPHEM")]
        pub plephem: String = wcsr_get_plephem, wcsr_set_plephem;
        /// Unit of the times and durations in this group, `TIMEUNIT`.
        #[doc(alias = "TIMEUNIT")]
        pub timeunit: String = wcsr_get_timeunit, wcsr_set_timeunit;
        /// Reference time as a date, `DATEREF`.
        #[doc(alias = "DATEREF")]
        pub dateref: String = wcsr_get_dateref, wcsr_set_dateref;
        /// Reference time as a Modified Julian Date, first part, `MJDREFI`.
        ///
        /// The reference time is the sum of `mjdrefi` and `mjdreff`. WCSLIB
        /// splits `MJDREF` into an integer and a fraction. A set
        /// [`Wcs`](crate::Wcs) has zero in both if no reference time is given.
        #[doc(alias = "MJDREFI")]
        #[doc(alias = "MJDREF")]
        #[doc(alias = "JDREF")]
        pub mjdrefi: Option<f64> = wcsr_get_mjdrefi, wcsr_set_mjdrefi;
        /// Reference time as a Modified Julian Date, second part, `MJDREFF`.
        #[doc(alias = "MJDREFF")]
        pub mjdreff: Option<f64> = wcsr_get_mjdreff, wcsr_set_mjdreff;
        /// Offset to add to the reference time, `TIMEOFFS`.
        #[doc(alias = "TIMEOFFS")]
        pub timeoffs: Option<f64> = wcsr_get_timeoffs, wcsr_set_timeoffs;
        /// Date of the observation, by default its start, `DATE-OBS`.
        #[doc(alias = "DATE-OBS")]
        pub dateobs: String = wcsr_get_dateobs, wcsr_set_dateobs;
        /// Date of the start of the observation, `DATE-BEG`.
        #[doc(alias = "DATE-BEG")]
        pub datebeg: String = wcsr_get_datebeg, wcsr_set_datebeg;
        /// Date of a representative midpoint of the observation, `DATE-AVG`.
        #[doc(alias = "DATE-AVG")]
        pub dateavg: String = wcsr_get_dateavg, wcsr_set_dateavg;
        /// Date of the end of the observation, `DATE-END`.
        #[doc(alias = "DATE-END")]
        pub dateend: String = wcsr_get_dateend, wcsr_set_dateend;
        /// `dateobs` as a Modified Julian Date, `MJD-OBS`.
        #[doc(alias = "MJD-OBS")]
        pub mjdobs: Option<f64> = wcsr_get_mjdobs, wcsr_set_mjdobs;
        /// `datebeg` as a Modified Julian Date, `MJD-BEG`.
        #[doc(alias = "MJD-BEG")]
        pub mjdbeg: Option<f64> = wcsr_get_mjdbeg, wcsr_set_mjdbeg;
        /// `dateavg` as a Modified Julian Date, `MJD-AVG`.
        #[doc(alias = "MJD-AVG")]
        pub mjdavg: Option<f64> = wcsr_get_mjdavg, wcsr_set_mjdavg;
        /// `dateend` as a Modified Julian Date, `MJD-END`.
        #[doc(alias = "MJD-END")]
        pub mjdend: Option<f64> = wcsr_get_mjdend, wcsr_set_mjdend;
        /// `dateobs` as a Julian epoch in years, `JEPOCH`.
        #[doc(alias = "JEPOCH")]
        pub jepoch: Option<f64> = wcsr_get_jepoch, wcsr_set_jepoch;
        /// `dateobs` as a Besselian epoch in years, `BEPOCH`.
        #[doc(alias = "BEPOCH")]
        pub bepoch: Option<f64> = wcsr_get_bepoch, wcsr_set_bepoch;
        /// Start of the observation relative to the reference time, `TSTART`.
        #[doc(alias = "TSTART")]
        pub tstart: Option<f64> = wcsr_get_tstart, wcsr_set_tstart;
        /// End of the observation relative to the reference time, `TSTOP`.
        #[doc(alias = "TSTOP")]
        pub tstop: Option<f64> = wcsr_get_tstop, wcsr_set_tstop;
        /// Effective exposure time, `XPOSURE`.
        #[doc(alias = "XPOSURE")]
        pub xposure: Option<f64> = wcsr_get_xposure, wcsr_set_xposure;
        /// Time from the start to the end of the observation, `TELAPSE`.
        #[doc(alias = "TELAPSE")]
        pub telapse: Option<f64> = wcsr_get_telapse, wcsr_set_telapse;
        /// Systematic error of the times, `TIMSYER`.
        #[doc(alias = "TIMSYER")]
        pub timsyer: Option<f64> = wcsr_get_timsyer, wcsr_set_timsyer;
        /// Random error of the times relative to each other, `TIMRDER`.
        #[doc(alias = "TIMRDER")]
        pub timrder: Option<f64> = wcsr_get_timrder, wcsr_set_timrder;
        /// Resolution of the times, `TIMEDEL`.
        #[doc(alias = "TIMEDEL")]
        pub timedel: Option<f64> = wcsr_get_timedel, wcsr_set_timedel;
        /// Position of a time stamp in its bin, from 0 for the start to 1 for
        /// the end, `TIMEPIXR`.
        #[doc(alias = "TIMEPIXR")]
        pub timepixr: Option<f64> = wcsr_get_timepixr, wcsr_set_timepixr;
    }
}

keyword_group! {
    /// Position of the observer.
    ///
    /// The geocentric coordinates `x`, `y`, `z` and the geodetic coordinates
    /// `l`, `b`, `h` are alternatives for the same position. WCSLIB does not
    /// derive one from the other here.
    #[doc(alias = "obsgeo")]
    pub struct ObserverKeywords {
        /// Geocentric ITRS coordinate X in m, `OBSGEO-X`.
        #[doc(alias = "OBSGEO-X")]
        pub obsgeo_x: Option<f64> = wcsr_get_obsgeo_x, wcsr_set_obsgeo_x;
        /// Geocentric ITRS coordinate Y in m, `OBSGEO-Y`.
        #[doc(alias = "OBSGEO-Y")]
        pub obsgeo_y: Option<f64> = wcsr_get_obsgeo_y, wcsr_set_obsgeo_y;
        /// Geocentric ITRS coordinate Z in m, `OBSGEO-Z`.
        #[doc(alias = "OBSGEO-Z")]
        pub obsgeo_z: Option<f64> = wcsr_get_obsgeo_z, wcsr_set_obsgeo_z;
        /// Geodetic longitude in degrees, `OBSGEO-L`.
        #[doc(alias = "OBSGEO-L")]
        pub obsgeo_l: Option<f64> = wcsr_get_obsgeo_l, wcsr_set_obsgeo_l;
        /// Geodetic latitude in degrees, `OBSGEO-B`.
        #[doc(alias = "OBSGEO-B")]
        pub obsgeo_b: Option<f64> = wcsr_get_obsgeo_b, wcsr_set_obsgeo_b;
        /// Height above the ellipsoid in m, `OBSGEO-H`.
        #[doc(alias = "OBSGEO-H")]
        pub obsgeo_h: Option<f64> = wcsr_get_obsgeo_h, wcsr_set_obsgeo_h;
        /// Name or URL of a spacecraft orbit file, `OBSORBIT`.
        #[doc(alias = "OBSORBIT")]
        pub obsorbit: String = wcsr_get_obsorbit, wcsr_set_obsorbit;
    }
}

keyword_group! {
    /// Velocities and frames that belong to a spectral axis.
    ///
    /// The frame of the axis itself is [`WcsParams::specsys`], its rest
    /// values are [`WcsParams::restfrq`] and [`WcsParams::restwav`].
    pub struct SpectralFrameKeywords {
        /// Frame in which the spectral coordinate is constant over the field
        /// of view, `SSYSOBS`.
        #[doc(alias = "SSYSOBS")]
        pub ssysobs: String = wcsr_get_ssysobs, wcsr_set_ssysobs;
        /// Velocity of the observer relative to the frame `SPECSYS` towards
        /// the source in m/s, `VELOSYS`.
        #[doc(alias = "VELOSYS")]
        pub velosys: Option<f64> = wcsr_get_velosys, wcsr_set_velosys;
        /// Redshift of the source, `ZSOURCE`.
        #[doc(alias = "ZSOURCE")]
        pub zsource: Option<f64> = wcsr_get_zsource, wcsr_set_zsource;
        /// Frame of `zsource`, `SSYSSRC`.
        #[doc(alias = "SSYSSRC")]
        pub ssyssrc: String = wcsr_get_ssyssrc, wcsr_set_ssyssrc;
        /// Angle of the velocity of the source for its radial and transverse
        /// components in degrees, `VELANGL`.
        #[doc(alias = "VELANGL")]
        pub velangl: Option<f64> = wcsr_get_velangl, wcsr_set_velangl;
    }
}

keyword_group! {
    /// Keywords for observations of the Sun and of bodies in the Solar
    /// System. Wraps `struct auxprm`.
    ///
    /// They are common conventions, not part of the FITS WCS standard.
    #[doc(alias = "auxprm")]
    #[derive(Copy)]
    pub struct AuxKeywords {
        /// Radius of the Sun in m, `RSUN_REF`.
        #[doc(alias = "RSUN_REF")]
        pub rsun_ref: Option<f64> = wcsr_get_rsun_ref, wcsr_set_rsun_ref;
        /// Distance from the center of the Sun to the observer in m,
        /// `DSUN_OBS`.
        #[doc(alias = "DSUN_OBS")]
        pub dsun_obs: Option<f64> = wcsr_get_dsun_obs, wcsr_set_dsun_obs;
        /// Carrington heliographic longitude of the observer in degrees,
        /// `CRLN_OBS`.
        #[doc(alias = "CRLN_OBS")]
        pub crln_obs: Option<f64> = wcsr_get_crln_obs, wcsr_set_crln_obs;
        /// Stonyhurst heliographic longitude of the observer in degrees,
        /// `HGLN_OBS`.
        #[doc(alias = "HGLN_OBS")]
        pub hgln_obs: Option<f64> = wcsr_get_hgln_obs, wcsr_set_hgln_obs;
        /// Heliographic latitude of the observer in degrees, `HGLT_OBS`.
        #[doc(alias = "HGLT_OBS")]
        pub hglt_obs: Option<f64> = wcsr_get_hglt_obs, wcsr_set_hglt_obs;
        /// Semi-major axis of the body in m, `A_RADIUS`.
        #[doc(alias = "A_RADIUS")]
        pub a_radius: Option<f64> = wcsr_get_a_radius, wcsr_set_a_radius;
        /// Semi-intermediate axis of the body in m, `B_RADIUS`.
        #[doc(alias = "B_RADIUS")]
        pub b_radius: Option<f64> = wcsr_get_b_radius, wcsr_set_b_radius;
        /// Semi-minor axis of the body in m, `C_RADIUS`.
        #[doc(alias = "C_RADIUS")]
        pub c_radius: Option<f64> = wcsr_get_c_radius, wcsr_set_c_radius;
        /// Bodycentric longitude of the observer in degrees, `BLON_OBS`.
        #[doc(alias = "BLON_OBS")]
        pub blon_obs: Option<f64> = wcsr_get_blon_obs, wcsr_set_blon_obs;
        /// Bodycentric latitude of the observer in degrees, `BLAT_OBS`.
        #[doc(alias = "BLAT_OBS")]
        pub blat_obs: Option<f64> = wcsr_get_blat_obs, wcsr_set_blat_obs;
        /// Bodycentric distance of the observer in m, `BDIS_OBS`.
        #[doc(alias = "BDIS_OBS")]
        pub bdis_obs: Option<f64> = wcsr_get_bdis_obs, wcsr_set_bdis_obs;
    }
}

impl WcsParams {
    axis_texts!(
        /// Names `CNAMEi` of the axes, for labels.
        #[doc(alias = "CNAME")]
        cname,
        set_cname,
        wcsr_get_cname,
        wcsr_set_cname
    );
    axis_optional_doubles!(
        /// Random errors `CRDERi` of the world coordinates. A header gives them
        /// in the units `CUNITi`.
        #[doc(alias = "CRDER")]
        crder,
        set_crder,
        wcsr_get_crder,
        wcsr_set_crder
    );
    axis_optional_doubles!(
        /// Systematic errors `CSYERi` of the world coordinates, as
        /// [`Self::crder`].
        #[doc(alias = "CSYER")]
        csyer,
        set_csyer,
        wcsr_get_csyer,
        wcsr_set_csyer
    );
    axis_optional_doubles!(
        /// Times `CZPHSi` at the zero point of phase axes, relative to the
        /// reference time and in the unit [`TimeKeywords::timeunit`].
        ///
        /// [`Self::into_wcs`] does not convert them.
        #[doc(alias = "CZPHS")]
        czphs,
        set_czphs,
        wcsr_get_czphs,
        wcsr_set_czphs
    );
    axis_optional_doubles!(
        /// Periods `CPERIi` of phase axes in the unit
        /// [`TimeKeywords::timeunit`].
        ///
        /// [`Self::into_wcs`] does not convert them.
        #[doc(alias = "CPERI")]
        cperi,
        set_cperi,
        wcsr_get_cperi,
        wcsr_set_cperi
    );

    /// Number of the binary-table column with the image arrays that this WCS
    /// describes, counted from 1.
    #[doc(alias = "colnum")]
    #[must_use]
    pub fn image_array_column(&self) -> Option<usize> {
        // SAFETY: self owns a valid struct.
        column(unsafe { native::wcsr_get_colnum(self.as_ptr()) })
    }

    /// Set or remove the column number of [`Self::image_array_column`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless the number is between 1 and
    /// 999.
    pub fn set_image_array_column(&mut self, number: Option<usize>) -> Result<(), Error> {
        let number = raw_column(number)?;
        // SAFETY: self owns a valid struct, borrowed exclusively.
        unsafe { native::wcsr_set_colnum(self.as_mut_ptr(), number) };
        Ok(())
    }

    /// Numbers of the binary-table columns that form the axes of a pixel
    /// list, counted from 1. One element per axis.
    #[doc(alias = "colax")]
    pub fn pixel_list_columns(&self) -> Vec<Option<usize>> {
        // SAFETY: the member is null or holds naxis values, unchanged while
        // self is borrowed.
        let columns = unsafe { slice(native::wcsr_get_colax(self.as_ptr()), self.naxis()) };
        columns.iter().copied().map(column).collect()
    }

    /// Set or remove the column numbers of [`Self::pixel_list_columns`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless there is one element per
    /// axis with a number between 1 and 999.
    pub fn set_pixel_list_columns(&mut self, numbers: &[Option<usize>]) -> Result<(), Error> {
        check_count("numbers", numbers.len(), self.naxis())?;
        let numbers = numbers
            .iter()
            .copied()
            .map(raw_column)
            .collect::<Result<Vec<_>, _>>()?;
        // SAFETY: numbers has the naxis elements that the shim copies.
        unsafe { native::wcsr_set_colax(self.as_mut_ptr(), numbers.as_ptr()) };
        Ok(())
    }

    /// Read the time keywords.
    #[must_use]
    pub fn time_keywords(&self) -> TimeKeywords {
        TimeKeywords::read(self)
    }

    /// Replace all time keywords.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] and changes nothing if a number is NaN
    /// or infinite, or a text is longer than 68 characters or not printable
    /// ASCII.
    pub fn set_time_keywords(&mut self, keywords: &TimeKeywords) -> Result<(), Error> {
        keywords.write(self, |_| Ok(()))
    }

    /// Read the position of the observer.
    #[must_use]
    pub fn observer_keywords(&self) -> ObserverKeywords {
        ObserverKeywords::read(self)
    }

    /// Replace all keywords for the position of the observer.
    ///
    /// # Errors
    ///
    /// As for [`Self::set_time_keywords`].
    pub fn set_observer_keywords(&mut self, keywords: &ObserverKeywords) -> Result<(), Error> {
        keywords.write(self, |_| Ok(()))
    }

    /// Read the velocities and frames that belong to a spectral axis.
    #[must_use]
    pub fn spectral_frame_keywords(&self) -> SpectralFrameKeywords {
        SpectralFrameKeywords::read(self)
    }

    /// Replace all velocities and frames that belong to a spectral axis.
    ///
    /// # Errors
    ///
    /// As for [`Self::set_time_keywords`].
    pub fn set_spectral_frame_keywords(
        &mut self,
        keywords: &SpectralFrameKeywords,
    ) -> Result<(), Error> {
        keywords.write(self, |_| Ok(()))
    }

    /// Read the keywords for the Sun and bodies in the Solar System.
    #[doc(alias = "aux")]
    #[must_use]
    pub fn aux_keywords(&self) -> AuxKeywords {
        AuxKeywords::read(self)
    }

    /// Replace all keywords for the Sun and bodies in the Solar System.
    /// Wraps `wcsauxi`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] and changes nothing if a number is NaN
    /// or infinite, and [`Error::Library`] if WCSLIB cannot allocate.
    #[doc(alias = "wcsauxi")]
    pub fn set_aux_keywords(&mut self, keywords: &AuxKeywords) -> Result<(), Error> {
        if *keywords == AuxKeywords::default() {
            // SAFETY: self owns a valid struct, borrowed exclusively.
            unsafe { native::wcsr_detach_aux(self.as_mut_ptr()) };
            return Ok(());
        }
        keywords.write(self, |params| {
            // SAFETY: params owns a valid struct, borrowed exclusively.
            WCS.call("wcsauxi", |error| unsafe {
                native::wcsr_attach_aux(params.as_mut_ptr(), error)
            })
        })
    }
}

fn column(number: c_int) -> Option<usize> {
    usize::try_from(number).ok().filter(|&number| number != 0)
}

fn raw_column(number: Option<usize>) -> Result<c_int, Error> {
    match number {
        None => Ok(0),
        Some(number @ 1..=MAX_COLUMN) => Ok(number as c_int),
        Some(_) => Err(Error::invalid("number", "needs to be between 1 and 999")),
    }
}

mod native {
    use std::ffi::{c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_get_colnum(wcs: *const c_void) -> c_int;
        pub fn wcsr_set_colnum(wcs: *mut c_void, number: c_int);
        pub fn wcsr_get_colax(wcs: *const c_void) -> *const c_int;
        pub fn wcsr_set_colax(wcs: *mut c_void, numbers: *const c_int);
        pub fn wcsr_attach_aux(wcs: *mut c_void, error: *mut ShimError) -> c_int;
        pub fn wcsr_detach_aux(wcs: *mut c_void);
    }
}
