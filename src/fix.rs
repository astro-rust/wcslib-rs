//! Repair of non-standard WCS keywords. Wraps `wcsfix.h`.
//!
//! Many headers predate the FITS WCS standard or deviate from it.
//! [`WcsParams::fix`] rewrites the usual deviations in standard form and
//! reports what it changed. It never runs on its own: parse, fix, then
//! [`into_wcs`](WcsParams::into_wcs). Astropy does the same in `WCS(header, fix=True)`.
//!
//! ```
//! use wcslib::fix::{FixOptions, FixOutcome, Fixer};
//! use wcslib::WcsParams;
//!
//! # fn main() -> Result<(), wcslib::Error> {
//! let mut header = String::new();
//! for card in [
//!     "WCSAXES = 3",
//!     "CTYPE1  = 'RA---GLS'",
//!     "CTYPE2  = 'DEC--GLS'",
//!     "CTYPE3  = 'FELO-HEL'",
//!     "CUNIT1  = 'DEG     '",
//!     "CUNIT2  = 'DEG     '",
//!     "CUNIT3  = 'M/SEC   '",
//!     "CRVAL1  = 83.6",
//!     "CRVAL2  = 22.0",
//!     "CRVAL3  = 5000.0",
//!     "CDELT1  = -0.1",
//!     "CDELT2  = 0.1",
//!     "CDELT3  = 100.0",
//!     "RESTFRQ = 1.42040575E9",
//!     "DATE-OBS= '31/12/99'",
//! ] {
//!     header.push_str(&format!("{card:80}"));
//! }
//! let mut params = WcsParams::from_header_bytes(header.as_bytes())?;
//!
//! // 'DEG' is not a FITS unit.
//! assert!(params.clone().into_wcs().is_err());
//!
//! let report = params.fix(&FixOptions::new())?;
//! println!("{report}");
//! // datfix: Set MJD-OBS to 51543.000000 from DATE-OBS.
//! // Changed DATE-OBS from '31/12/99' to '1999-12-31'
//! // unitfix: Changed units: ...
//! // spcfix: Changed CTYPE3 from 'FELO-HEL' to 'VOPT-F2W', and SPECSYS to 'BARYCENT' (VELREF=0)
//! // celfix: Success
//! assert!(report[Fixer::Date].is_changed());
//! assert_eq!(report[Fixer::Cylindrical], FixOutcome::Skipped);
//! assert!(report.errors().next().is_none());
//!
//! let wcs = params.into_wcs()?;
//! assert_eq!(wcs.ctype(), ["RA---SFL", "DEC--SFL", "VOPT-F2W"]);
//! assert_eq!(wcs.cunit(), ["deg", "deg", "m/s"]);
//! # Ok(())
//! # }
//! ```
//!
//! | [`Fixer`] | WCSLIB | Repairs |
//! | --- | --- | --- |
//! | [`Cd`](Fixer::Cd) | `cdfix` | Axes without any `CDi_j`, which would make the matrix singular |
//! | [`Date`](Fixer::Date) | `datfix` | Old date formats. Derives `MJD-OBS` from `DATE-OBS` or the reverse, also for the other dates |
//! | [`Observatory`](Fixer::Observatory) | `obsfix` | Derives `OBSGEO-X/Y/Z` from `OBSGEO-L/B/H` or the reverse |
//! | [`Unit`](Fixer::Unit) | `unitfix` | Non-standard units such as `DEG` |
//! | [`Spectral`](Fixer::Spectral) | `spcfix` | AIPS spectral types such as `FELO-HEL` |
//! | [`Celestial`](Fixer::Celestial) | `celfix` | AIPS projections `NCP` and `GLS` |
//! | [`Cylindrical`](Fixer::Cylindrical) | `cylfix` | Cylindrical projections with the reference point too far from the image |
//!
//! [`WcsParams::into_wcs`] itself understands the AIPS spectral types and
//! projections. The fixers also put the standard form into the keywords, for
//! writing the header. They work on the values only: keywords with
//! non-standard names are the parser's task.
//!
//! Supply the lookup tables of `-TAB` axes first. Until then, the last two fixers
//! fail with [`Error::MissingTables`], because they set up a copy of the WCS.
//!
//! [`WcsParams::split_cd`] is a separate operation. It replaces a `CDi_j`
//! matrix by `PCi_j` and meaningful `CDELTi`.
//!
//! # Not included
//!
//! `wcsfix` and `wcsfixi` run all fixers. [`WcsParams::fix`] calls the same
//! functions in the same order, to keep the message of each.

use std::ffi::c_int;
use std::fmt;
use std::iter::Zip;
use std::ops::Index;
use std::slice;

use crate::error::Error;
#[cfg(doc)]
use crate::error::ErrorKind;
use crate::ffi::{ShimError, status_codes};
use crate::params::{WcsParams, check_count};
use crate::units::AmbiguousUnits;

status_codes!(CODES, wcsr_fix_kind, wcsr_fix_text);

/// A repair function of WCSLIB.
///
/// The order is the one in which [`WcsParams::fix`] runs them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Fixer {
    /// `cdfix`, see [`WcsParams::fix_cd`].
    Cd,
    /// `datfix`, see [`WcsParams::fix_dates`].
    Date,
    /// `obsfix`, see [`WcsParams::fix_observatory`].
    Observatory,
    /// `unitfix`, see [`WcsParams::fix_units`].
    Unit,
    /// `spcfix`, see [`WcsParams::fix_spectral_type`].
    Spectral,
    /// `celfix`, see [`WcsParams::fix_projection`].
    Celestial,
    /// `cylfix`, see [`WcsParams::fix_cylindrical`].
    Cylindrical,
}

impl Fixer {
    /// All fixers in the order in which they run.
    pub const ALL: &'static [Self] = &[
        Self::Cd,
        Self::Date,
        Self::Observatory,
        Self::Unit,
        Self::Spectral,
        Self::Celestial,
        Self::Cylindrical,
    ];

    /// The name of the WCSLIB function, for example `datfix`.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Cd => "cdfix",
            Self::Date => "datfix",
            Self::Observatory => "obsfix",
            Self::Unit => "unitfix",
            Self::Spectral => "spcfix",
            Self::Celestial => "celfix",
            Self::Cylindrical => "cylfix",
        }
    }
}

impl fmt::Display for Fixer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// What a fixer did.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub enum FixOutcome {
    /// The fixer did not run, because [`FixOptions`] has no image size.
    Skipped,
    /// Nothing to repair.
    NoChange,
    /// Values were changed.
    Changed {
        /// WCSLIB's description of the changes, which can have several lines.
        /// At most 1023 characters: the end is missing if several dates are
        /// much longer than usual.
        /// `Success` from the fixers without a description: `cdfix`,
        /// `celfix` and `cylfix`.
        message: String,
    },
    /// The values are invalid or inconsistent.
    ///
    /// `datfix` and `obsfix` can have changed some values before they found
    /// an invalid one. The message then lists these changes too. The other
    /// fixers leave all values as they were.
    Failed {
        /// The failure with WCSLIB's message.
        error: Error,
    },
}

impl FixOutcome {
    /// Whether the fixer succeeded and changed values.
    #[must_use]
    pub fn is_changed(&self) -> bool {
        matches!(self, Self::Changed { .. })
    }

    /// The error of a failed fixer.
    #[must_use]
    pub fn error(&self) -> Option<&Error> {
        match self {
            Self::Failed { error } => Some(error),
            _ => None,
        }
    }
}

impl fmt::Display for FixOutcome {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Skipped => f.write_str("Skipped"),
            Self::NoChange => f.write_str("No change"),
            Self::Changed { message } => f.write_str(message),
            Self::Failed { error } => error.fmt(f),
        }
    }
}

/// The outcome of every fixer, returned by [`WcsParams::fix`].
///
/// Index it with a [`Fixer`]. [`Display`](fmt::Display) prints the changes
/// and failures, one fixer after the other.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct FixReport {
    outcomes: [FixOutcome; 7],
}

impl FixReport {
    /// All outcomes in the order in which the fixers ran.
    #[must_use]
    pub fn iter(&self) -> FixReportIter<'_> {
        FixReportIter(Fixer::ALL.iter().zip(&self.outcomes))
    }

    /// Whether any fixer succeeded and changed values.
    pub fn is_changed(&self) -> bool {
        self.outcomes.iter().any(FixOutcome::is_changed)
    }

    /// The errors of the fixers that failed.
    ///
    /// A failure is no obstacle to [`WcsParams::into_wcs`] if it concerns values
    /// outside the transformation, such as dates.
    pub fn errors(&self) -> impl Iterator<Item = (Fixer, &Error)> {
        self.iter()
            .filter_map(|(fixer, outcome)| Some((fixer, outcome.error()?)))
    }
}

impl<'a> IntoIterator for &'a FixReport {
    type Item = (Fixer, &'a FixOutcome);
    type IntoIter = FixReportIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// Iterator over a [`FixReport`], made by [`FixReport::iter`].
#[derive(Debug, Clone)]
pub struct FixReportIter<'a>(Zip<slice::Iter<'a, Fixer>, slice::Iter<'a, FixOutcome>>);

impl<'a> Iterator for FixReportIter<'a> {
    type Item = (Fixer, &'a FixOutcome);

    fn next(&mut self) -> Option<Self::Item> {
        self.0.next().map(|(&fixer, outcome)| (fixer, outcome))
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.0.size_hint()
    }
}

impl ExactSizeIterator for FixReportIter<'_> {}

impl Index<Fixer> for FixReport {
    type Output = FixOutcome;

    fn index(&self, fixer: Fixer) -> &FixOutcome {
        &self.outcomes[fixer as usize]
    }
}

impl fmt::Display for FixReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut empty = true;
        for (fixer, outcome) in self {
            if matches!(
                outcome,
                FixOutcome::Changed { .. } | FixOutcome::Failed { .. }
            ) {
                if !empty {
                    f.write_str("\n")?;
                }
                write!(f, "{fixer}: {outcome}")?;
                empty = false;
            }
        }
        if empty {
            f.write_str("No change")?;
        }
        Ok(())
    }
}

/// Options of [`WcsParams::fix`].
///
/// ```
/// use wcslib::fix::FixOptions;
/// use wcslib::units::AmbiguousUnits;
///
/// let options = FixOptions::new()
///     .ambiguous_units(AmbiguousUnits::AS_TIME)
///     .image_size([1024, 512]);
/// # let _ = options;
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FixOptions {
    ambiguous_units: AmbiguousUnits,
    image_size: Option<Vec<usize>>,
}

impl FixOptions {
    /// Keep ambiguous units and skip [`Fixer::Cylindrical`].
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Set how to read the units `S`, `H` and `D`.
    #[must_use]
    pub fn ambiguous_units(mut self, units: AmbiguousUnits) -> Self {
        self.ambiguous_units = units;
        self
    }

    /// Set the number of pixels along each axis, `NAXISj`, for
    /// [`Fixer::Cylindrical`], which is skipped without it. One value per WCS
    /// axis: add 1 for axes that the image does not have.
    #[doc(alias = "NAXIS")]
    #[must_use]
    pub fn image_size(mut self, size: impl Into<Vec<usize>>) -> Self {
        self.image_size = Some(size.into());
        self
    }
}

/// What [`WcsParams::fix_observatory`] does if one of the triplets
/// `OBSGEO-X/Y/Z` and `OBSGEO-L/B/H` is complete and the other in part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum IncompleteTriplet {
    /// Derive the missing values. [`WcsParams::fix`] does this.
    #[default]
    Complete,
    /// Derive all values of the incomplete triplet.
    Replace,
    /// Change nothing and report a failure.
    Reject,
}

/// Options of [`WcsParams::split_cd`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SplitCdOptions {
    recompose_pc: bool,
    permute_axes: bool,
}

impl SplitCdOptions {
    /// Accept only a `CDi_j` matrix, and keep the order of the axes.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Also normalize a given `PCi_j` with `CDELTi`, instead of an error.
    #[must_use]
    pub fn recompose_pc(mut self) -> Self {
        self.recompose_pc = true;
        self
    }

    /// Try to reorder the world axes to make `PCi_j` as diagonal as possible,
    /// with longitude directly before latitude.
    ///
    /// All keywords of the world axes, such as `CTYPEi`, move along. If two
    /// axes would take the same place, WCSLIB may keep the original order.
    /// Check the axis indices after the split.
    ///
    /// ```
    /// use wcslib::fix::SplitCdOptions;
    /// use wcslib::{PixelOrigin, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let mut params = WcsParams::new(3)?;
    /// params.set_ctype(&["DEC--TAN", "FREQ", "RA---TAN"])?;
    /// // Both frequency and longitude depend on the first pixel coordinate.
    /// params.set_cd(&[0.0, 0.0, 0.1, 1e6, 0.0, 0.0, 0.0001, -0.1, 0.0])?;
    /// params.split_cd(SplitCdOptions::new().permute_axes())?;
    /// let wcs = params.into_wcs()?;
    /// let frequency = wcs.spectral_axis().unwrap();
    /// let world = wcs.pixel_to_world_one([2.0, 0.0, 0.0], PixelOrigin::OneBased)?;
    /// assert!((world[frequency] - 2e6).abs() < 1e-6);
    /// # Ok(())
    /// # }
    /// ```
    #[must_use]
    pub fn permute_axes(mut self) -> Self {
        self.permute_axes = true;
        self
    }
}

/// Repair of non-standard values. See the [`fix`](crate::fix) module.
impl WcsParams {
    /// Run all fixers and report what they did. Wraps `wcsfixi`.
    ///
    /// The value stays unset: call [`Self::into_wcs`] next. If
    /// [`Fixer::Celestial`] or [`Fixer::Cylindrical`] changes something, the
    /// keywords also have the normalized form that [`Self::into_wcs`] gives them.
    ///
    /// A fixer that fails does not stop the others. Its error is in the
    /// report.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the image size does not have one
    /// value per axis, or a value is too large.
    #[doc(alias = "wcsfixi")]
    #[doc(alias = "wcsfix")]
    pub fn fix(&mut self, options: &FixOptions) -> Result<FixReport, Error> {
        let size = options
            .image_size
            .as_deref()
            .map(|size| self.image_size(size))
            .transpose()?;
        Ok(FixReport {
            outcomes: [
                self.fix_cd(),
                self.fix_dates(),
                self.fix_observatory(IncompleteTriplet::Complete),
                self.fix_units(options.ambiguous_units),
                self.fix_spectral_type(),
                self.fix_projection(),
                match size {
                    Some(size) => self.run_on_copy(Fixer::Cylindrical, &size),
                    None => FixOutcome::Skipped,
                },
            ],
        })
    }

    /// Set `CDi_i = 1` for axes without any `CDi_j`. Wraps `cdfix`.
    ///
    /// `CDi_j` that are not given are zero if the header has others, which
    /// makes the matrix singular.
    #[doc(alias = "cdfix")]
    pub fn fix_cd(&mut self) -> FixOutcome {
        self.run(Fixer::Cd, 0, &[])
    }

    /// Bring dates into the form `YYYY-MM-DDThh:mm:ss`, and derive dates from
    /// MJD values and the reverse. Wraps `datfix`.
    ///
    /// Works on `DATEREF`, `DATE-OBS`, `DATE-BEG`, `DATE-AVG`, `DATE-END` and
    /// their `MJD` counterparts. `DATE-OBS` can also have the old form
    /// `DD/MM/YY`, and `MJD-OBS` can come from `JEPOCH` or `BEPOCH`. A date
    /// and an MJD that differ by more than 0.001 days are an error,
    /// and so is a date or time that does not exist.
    #[doc(alias = "datfix")]
    pub fn fix_dates(&mut self) -> FixOutcome {
        self.run(Fixer::Date, 0, &[])
    }

    /// Derive the geocentric position of the observatory, `OBSGEO-X/Y/Z` in
    /// m, from the geodetic one, `OBSGEO-L/B` in degrees and `OBSGEO-H` in m,
    /// or the reverse. Wraps `obsfix`.
    ///
    /// Uses the IAU (1976) ellipsoid. Positions that differ by more than 1 m
    /// are an error.
    ///
    /// Without a geodetic equivalent, as for `OBSGEO-X/Y/Z = 0`, nothing
    /// changes.
    #[doc(alias = "obsfix")]
    #[doc(alias = "OBSGEO")]
    pub fn fix_observatory(&mut self, incomplete: IncompleteTriplet) -> FixOutcome {
        let control = match incomplete {
            IncompleteTriplet::Complete => 0,
            IncompleteTriplet::Replace => 1,
            IncompleteTriplet::Reject => 2,
        };
        self.run(Fixer::Observatory, control, &[])
    }

    /// Translate common non-standard units, such as `DEG` to `deg`. Wraps
    /// `unitfix`.
    ///
    /// Units that are not recognized stay as they are. [`Self::into_wcs`] rejects
    /// them if it needs them.
    #[doc(alias = "unitfix")]
    pub fn fix_units(&mut self, ambiguous: AmbiguousUnits) -> FixOutcome {
        let control = c_int::from(ambiguous.contains(AmbiguousUnits::SECONDS))
            | c_int::from(ambiguous.contains(AmbiguousUnits::HOURS)) << 1
            | c_int::from(ambiguous.contains(AmbiguousUnits::DAYS)) << 2;
        self.run(Fixer::Unit, control, &[])
    }

    /// Translate an AIPS spectral type, such as `FREQ-LSR` or `FELO-HEL`, to
    /// the standard `CTYPEi` and `SPECSYS`. Wraps `spcfix`.
    ///
    /// [`Self::velref`] takes part in the translation. A `SPECSYS` that is
    /// given stays.
    #[doc(alias = "spcfix")]
    pub fn fix_spectral_type(&mut self) -> FixOutcome {
        self.run(Fixer::Spectral, 0, &[])
    }

    /// Translate the AIPS projections `NCP` to `SIN` and `GLS` to `SFL`, with
    /// the `PVi_m` that they need. Wraps `celfix`.
    ///
    /// Runs the setup of [`Self::into_wcs`] on a copy and fails if that fails.
    #[doc(alias = "celfix")]
    pub fn fix_projection(&mut self) -> FixOutcome {
        self.run_on_copy(Fixer::Celestial, &[])
    }

    /// Move the reference point of a cylindrical projection to the centre of
    /// the image if parts of it are more than 180° of native longitude
    /// away. Wraps `cylfix`.
    ///
    /// Such parts have no valid coordinates otherwise. See section 7.3.4 of
    /// [WCS Paper I](https://doi.org/10.1051/0004-6361:20021326).
    ///
    /// `image_size` has the number of pixels along each axis, `NAXISj`. At
    /// most 15 axes are possible. A repair does not move any pixel on the
    /// sky. It fails for a WCS with distortions or with a fiducial point set
    /// by `PVi_1` or `PVi_2` of the longitude axis.
    ///
    /// Runs the setup of [`Self::into_wcs`] on a copy and fails if that fails.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless `image_size` has one value
    /// per axis, or if a value is too large.
    #[doc(alias = "cylfix")]
    pub fn fix_cylindrical(&mut self, image_size: &[usize]) -> Result<FixOutcome, Error> {
        let size = self.image_size(image_size)?;
        Ok(self.run_on_copy(Fixer::Cylindrical, &size))
    }

    /// Replace the matrix `CDi_j` by `PCi_j` and `CDELTi` with a meaningful
    /// scale. Wraps `wcspcx`.
    ///
    /// The columns of the new `PCi_j` are unit vectors, often a pure
    /// rotation. `CDELTi` is negative for the longitude axis and positive for
    /// the latitude axis. The transformation from pixel to world coordinates
    /// stays the same, apart from the order of the world axes with
    /// [`SplitCdOptions::permute_axes`].
    ///
    /// Returns the rotation angles in degrees of the longitude and the
    /// latitude axis, or `None` without celestial axes. The angles are equal
    /// for a pure rotation. Their difference measures the skew.
    ///
    /// The keywords have the normalized form of [`Self::into_wcs`] afterwards. On
    /// an error they stay as they were.
    ///
    /// ```
    /// use wcslib::fix::SplitCdOptions;
    /// use wcslib::WcsParams;
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let (sin, cos) = 30_f64.to_radians().sin_cos();
    /// let mut params = WcsParams::new(2)?;
    /// params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
    /// params.set_cd(&[-0.1 * cos, 0.1 * sin, 0.1 * sin, 0.1 * cos])?;
    ///
    /// let angles = params.split_cd(SplitCdOptions::new())?.unwrap();
    /// assert!((angles[0] - 30.0).abs() < 1e-10);
    /// assert!((angles[1] - 30.0).abs() < 1e-10);
    /// assert!((params.cdelt()[0] + 0.1).abs() < 1e-14);
    /// assert!((params.cdelt()[1] - 0.1).abs() < 1e-14);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns an error if the matrix is not given as `CDi_j`, for a
    /// distortion that is defined together with `CDi_j`, such as `TPV`, and if
    /// [`Self::into_wcs`] would fail.
    ///
    /// Some valid matrices are also an error, of the kind
    /// [`ErrorKind::SingularMatrix`]. WCSLIB solves linear equations for the
    /// squares of `CDELTi`. They have no unique solution for a rotation by
    /// exactly 45° or 135° with equal scales, and no positive one for some
    /// matrices with a strong skew.
    #[doc(alias = "wcspcx")]
    pub fn split_cd(&mut self, options: SplitCdOptions) -> Result<Option<[f64; 2]>, Error> {
        self.check_conventions()?;
        let mut copy = self.try_clone()?;
        let mut angles = [0.0; 2];
        let mut celestial = 0;
        // SAFETY: copy owns an initialized struct. angles has two elements.
        CODES.call("wcspcx", |error| unsafe {
            native::wcsr_split_cd(
                copy.as_mut_ptr(),
                options.recompose_pc.into(),
                options.permute_axes.into(),
                angles.as_mut_ptr(),
                &mut celestial,
                error,
            )
        })?;
        *self = copy;
        Ok((celestial != 0).then_some(angles))
    }

    /// Check and convert the axis lengths, of which WCSLIB reads `naxis`.
    fn image_size(&self, size: &[usize]) -> Result<Vec<c_int>, Error> {
        check_count("image_size", size.len(), self.naxis())?;
        size.iter()
            .map(|&length| {
                c_int::try_from(length)
                    .map_err(|_| Error::invalid("image_size", "is too large for WCSLIB"))
            })
            .collect()
    }

    /// Run a fixer that calls `wcsset`. It normalizes values, and can stop
    /// half-way, so keep the result only if there is a repair.
    fn run_on_copy(&mut self, fixer: Fixer, size: &[c_int]) -> FixOutcome {
        let mut copy = match self.check_conventions().and_then(|()| self.try_clone()) {
            Ok(copy) => copy,
            Err(error) => return FixOutcome::Failed { error },
        };
        let outcome = copy.run(fixer, 0, size);
        if outcome.is_changed() {
            *self = copy;
        }
        outcome
    }

    fn run(&mut self, fixer: Fixer, control: c_int, size: &[c_int]) -> FixOutcome {
        let mut error = ShimError::new();
        // SAFETY: self owns an initialized struct. Only cylfix reads size,
        // which then has naxis elements.
        let status = unsafe {
            native::wcsr_fix(
                self.as_mut_ptr(),
                fixer as c_int,
                control,
                size.as_ptr(),
                &mut error,
            )
        };
        if status == native::wcsr_fix_no_change() {
            return FixOutcome::NoChange;
        }
        let report = CODES.error(fixer.name(), status, &error);
        if status == 0 {
            FixOutcome::Changed {
                message: report.message,
            }
        } else {
            FixOutcome::Failed {
                error: report.into(),
            }
        }
    }
}

mod native {
    use std::ffi::{c_double, c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub safe fn wcsr_fix_no_change() -> c_int;
        pub fn wcsr_fix(
            wcs: *mut c_void,
            fixer: c_int,
            control: c_int,
            naxis: *const c_int,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_split_cd(
            wcs: *mut c_void,
            recompose: c_int,
            permute: c_int,
            angles: *mut c_double,
            celestial: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;

    use super::*;

    #[test]
    fn a_repair_leaves_the_struct_unset() {
        unsafe extern "C" {
            fn wcsprt(wcs: *const c_void) -> c_int;
        }
        let mut params = WcsParams::new(2).unwrap();
        params.set_ctype(&["RA---GLS", "DEC--GLS"]).unwrap();
        assert!(params.fix_projection().is_changed());
        // SAFETY: params owns an initialized struct.
        let (_, text) = crate::ffi::capture(|| unsafe { wcsprt(params.as_ptr()) }).unwrap();
        assert!(text.contains("UNINITIALIZED"), "{text}");
    }
}
