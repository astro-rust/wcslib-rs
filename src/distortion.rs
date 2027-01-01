//! Distortion functions of pixel coordinates. Wraps `dis.h`.
//!
//! A real camera does not map the sky onto its pixels along straight lines.
//! FITS headers describe the difference with a polynomial. In the chain from
//! pixel to world coordinates it has one of two places, see [`Stage`]:
//!
//! | Convention | [`DistortionKind`] | Stage | Keywords |
//! | --- | --- | --- | --- |
//! | SIP | `Sip` | prior | `A_p_q`, `B_p_q`, `AP_p_q`, `BP_p_q` |
//! | TPV | `Tpv` | sequent | `CTYPEia = 'RA---TPV'`, `PVi_ma` |
//! | TNX, ZPX | `Tnx`, `Zpx` | sequent | `CTYPEi = 'RA---TNX'`, `WATi_nnn` |
//! | Digitized Sky Survey | `Dss` | sequent | `AMDXm`, `AMDYm`, plate keywords |
//! | WCS Paper IV (draft) | `Tpd`, `Polynomial` and all above | both | `CPDISja` with `DPja`, `CQDISia` with `DQia` |
//!
//! WCSLIB does not evaluate the lookup tables of Paper IV
//! (`CPDISja = 'Lookup'`, `D2IMDISj`). A header that has them is refused with
//! [`Error::UnsupportedHeader`].
//!
//! # Distortions in a header
//!
//! ```
//! use wcslib_rust::distortion::DistortionKind;
//! use wcslib_rust::{PixelOrigin, Wcs};
//!
//! let cards = [
//!     "NAXIS   = 2",
//!     "CTYPE1  = 'RA---TAN-SIP'",
//!     "CTYPE2  = 'DEC--TAN-SIP'",
//!     "CRPIX1  = 500.0",
//!     "CRPIX2  = 500.0",
//!     "CD1_1   = -0.001",
//!     "CD2_2   = 0.001",
//!     "CRVAL1  = 83.6",
//!     "CRVAL2  = 22.0",
//!     "A_ORDER = 2",
//!     "A_2_0   = 1.0E-5",
//!     "B_ORDER = 2",
//!     "B_0_2   = 2.0E-5",
//! ]
//! .map(|text| {
//!     let mut card = [b' '; 80];
//!     card[..text.len()].copy_from_slice(text.as_bytes());
//!     card
//! });
//! let wcs = Wcs::from_fits_cards(&cards)?;
//! let sip = wcs.prior_distortion().expect("the header has SIP");
//! assert_eq!(sip.axes[0].as_ref().unwrap().kind, DistortionKind::Sip);
//!
//! // The transforms of `Wcs` apply it, in both directions.
//! let world = wcs.pixel_to_world(&[1.0, 1.0], PixelOrigin::FitsOneBased)?;
//! let pixel = wcs.world_to_pixel(world.values(), PixelOrigin::FitsOneBased)?;
//! assert!((pixel.values()[0] - 1.0).abs() < 1e-9);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! # A distortion on its own
//!
//! Describe it with [`DistortionParams`]. [`Distortion`] evaluates it, and
//! [`Linear::with_distortion`](crate::linear::Linear::with_distortion) combines
//! it with a linear transformation.
//!
//! ```
//! use wcslib_rust::distortion::*;
//!
//! // x' = x + 1e-5 x^2 on the first of two axes.
//! let mut params = DistortionParams::new(Stage::Prior, 2);
//! params.axes[0] = Some(
//!     AxisDistortion::new(DistortionKind::Tpd)
//!         .with("NAXES", 2)
//!         .with("TPD.FWD.4", 1e-5),
//! );
//! let distortion = Distortion::new(&params)?;
//! let distorted = distortion.distort(&[100.0, 50.0])?;
//! assert_eq!(distorted.values(), [100.1, 50.0]);
//! let original = distortion.undistort(distorted.values())?;
//! assert!((original.values()[0] - 100.0).abs() < 1e-9);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! # Points to know
//!
//! - **The polynomials of TPV, TNX and ZPX come before `CDELTia`.** The
//!   conventions define them for a `CDi_ja` matrix in degrees. WCSLIB follows
//!   that order for a header with `PCi_ja` and `CDELTia` too. The two forms of
//!   the same matrix then give different positions unless `CDELTia` is 1 or
//!   the coefficients are rescaled. Other software may scale first.
//! - **`-SIP` in `CTYPEia` has no effect.** The coefficients decide. Astropy
//!   behaves the same and logs a message if the suffix is missing.
//! - **TPV without `PVi_1a`.** The convention defines a default of 1, which
//!   WCSLIB applies.
//! - **The inverse is iterative** and assumes that the distortion is small
//!   and smooth. A row that does not converge in 30 steps is invalid.
//! - **Speed.** WCSLIB transforms coordinates with a distortion one row at a
//!   time and allocates memory for each. Expect a large factor compared with
//!   the same WCS without distortion, most of all from world to pixel.

use std::ffi::{c_char, c_int, c_void};
use std::fmt;
use std::ptr::{self, NonNull};

use crate::coordinates::{Coordinates, PixelOrigin, Status};
use crate::error::{Error, ErrorKind};
use crate::ffi::{self, FIELD, ShimError};
use crate::linear;
use crate::wcs::Wcs;

/// Place of a distortion in the chain from pixel to world coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// Before the linear transformation matrix, on pixel coordinates.
    #[doc(alias = "dispre")]
    #[doc(alias = "CPDISja")]
    Prior,
    /// After the matrix and before `CDELTia`, on intermediate pixel
    /// coordinates.
    #[doc(alias = "disseq")]
    #[doc(alias = "CQDISia")]
    Sequent,
}

impl Stage {
    /// Number of the stage for `lindist`.
    pub(crate) fn sequence(self) -> c_int {
        match self {
            Self::Prior => 1,
            Self::Sequent => 2,
        }
    }
}

/// Distortion function of an axis, a value of `CPDISja` or `CQDISia`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[doc(alias = "dtype")]
pub enum DistortionKind {
    /// `TPV`: the polynomial of the TPV projection, with fields `TPV.m`.
    Tpv,
    /// `TPD`: template polynomial of degree 9, which can express all others.
    /// Fields `TPD.FWD.m`, `TPD.REV.m` and `AUX.k.COEFF.m`.
    Tpd,
    /// `SIP`: simple imaging polynomial, with fields `SIP.FWD.p_q` and
    /// `SIP.REV.p_q`.
    Sip,
    /// `DSS`: plate solution of the Digitized Sky Survey, with fields
    /// `DSS.AMD.m`.
    Dss,
    /// `WAT-TNX`: the polynomial of the TNX projection of IRAF, with fields
    /// such as `WAT.CHBY.m_n`.
    Tnx,
    /// `WAT-ZPX`: the polynomial of the ZPX projection of IRAF.
    Zpx,
    /// `Polynomial`: general polynomial of Paper IV, with fields `NTERMS`,
    /// `TERM.m.COEFF` and so on. WCSLIB computes it as TPD if possible.
    Polynomial,
    /// `Polynomial*`: as `Polynomial`, never computed as TPD.
    GeneralPolynomial,
    /// Any other name. WCSLIB refuses those that it does not know.
    Other(String),
}

impl DistortionKind {
    /// WCSLIB's name of the function.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Tpv => "TPV",
            Self::Tpd => "TPD",
            Self::Sip => "SIP",
            Self::Dss => "DSS",
            Self::Tnx => "WAT-TNX",
            Self::Zpx => "WAT-ZPX",
            Self::Polynomial => "Polynomial",
            Self::GeneralPolynomial => "Polynomial*",
            Self::Other(name) => name,
        }
    }
}

impl From<&str> for DistortionKind {
    fn from(name: &str) -> Self {
        match name {
            "TPV" => Self::Tpv,
            "TPD" => Self::Tpd,
            "SIP" => Self::Sip,
            "DSS" => Self::Dss,
            "WAT-TNX" => Self::Tnx,
            "WAT-ZPX" => Self::Zpx,
            "Polynomial" => Self::Polynomial,
            "Polynomial*" => Self::GeneralPolynomial,
            other => Self::Other(other.to_owned()),
        }
    }
}

/// Value of a [`Record`]. WCSLIB accepts either type for every field.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RecordValue {
    /// A value without decimal point or exponent.
    Integer(i32),
    /// Any other value.
    Float(f64),
}

impl RecordValue {
    /// The value as a floating point number. Equivalent to `dpkeyd`.
    #[doc(alias = "dpkeyd")]
    #[must_use]
    pub fn as_f64(self) -> f64 {
        match self {
            Self::Integer(value) => value.into(),
            Self::Float(value) => value,
        }
    }
}

impl From<i32> for RecordValue {
    fn from(value: i32) -> Self {
        Self::Integer(value)
    }
}

impl From<f64> for RecordValue {
    fn from(value: f64) -> Self {
        Self::Float(value)
    }
}

/// A parameter of a distortion function, one `DPja` or `DQia` keyrecord.
///
/// The keyrecord `DP1 = 'AXIS.2: 1'` is the field `AXIS.2` with the value 1
/// on the first axis. `dis.h` lists the fields of each function. Numbers in a
/// field name and axis numbers in values are one-based, as in FITS.
#[derive(Debug, Clone, PartialEq)]
#[doc(alias = "dpkey")]
pub struct Record {
    /// Field name, without the keyword.
    pub field: String,
    /// Value of the field.
    pub value: RecordValue,
}

/// Distortion function of one axis with its parameters.
#[derive(Debug, Clone, PartialEq)]
pub struct AxisDistortion {
    /// The function.
    pub kind: DistortionKind,
    /// Parameters in the order of the header. Every function needs `NAXES`,
    /// the number of coordinates that it depends on.
    pub records: Vec<Record>,
    /// Largest absolute correction in the image (`CPERRja`, `CQERRia` or
    /// `A_DMAX`), 0 if unknown. Informative only.
    #[doc(alias = "maxdis")]
    pub max_correction: f64,
}

impl AxisDistortion {
    /// A function without parameters.
    #[must_use]
    pub fn new(kind: DistortionKind) -> Self {
        Self {
            kind,
            records: Vec::new(),
            max_correction: 0.0,
        }
    }

    /// Append a parameter. Pass an `i32` or `f64` value.
    #[doc(alias = "dpfill")]
    #[must_use]
    pub fn with(mut self, field: &str, value: impl Into<RecordValue>) -> Self {
        self.records.push(Record {
            field: field.to_owned(),
            value: value.into(),
        });
        self
    }

    /// Value of the last parameter with this field name.
    #[must_use]
    pub fn get(&self, field: &str) -> Option<RecordValue> {
        let mut records = self.records.iter().rev();
        records
            .find(|record| record.field == field)
            .map(|record| record.value)
    }
}

/// Description of the distortions of one [`Stage`]: the given members of a
/// `struct disprm`.
#[derive(Debug, Clone, PartialEq)]
#[doc(alias = "disprm")]
pub struct DistortionParams {
    /// Place in the chain of transformations.
    pub stage: Stage,
    /// One element per axis, `None` for an axis without distortion.
    pub axes: Vec<Option<AxisDistortion>>,
    /// Largest correction of all axes combined (`DVERRa`), 0 if unknown.
    /// Informative only.
    #[doc(alias = "totdis")]
    pub max_correction: f64,
}

impl DistortionParams {
    /// Describe `naxis` axes without distortion, to fill in.
    #[must_use]
    pub fn new(stage: Stage, naxis: usize) -> Self {
        Self {
            stage,
            axes: vec![None; naxis],
            max_correction: 0.0,
        }
    }

    /// Copy the given members of a `struct disprm`.
    ///
    /// # Safety
    ///
    /// `dis` must be null or point to an initialized struct.
    pub(crate) unsafe fn read(dis: *const c_void, stage: Stage) -> Option<Self> {
        if dis.is_null() {
            return None;
        }
        // SAFETY: the struct is valid. Its arrays have naxis and ndp
        // elements, and the texts FIELD characters.
        unsafe {
            let naxis = native::wcsr_dis_naxis(dis);
            let mut params = Self::new(stage, 0);
            params.max_correction = native::wcsr_dis_total(dis);
            for axis in 0..naxis {
                let mut max_correction = 0.0;
                let name = native::wcsr_dis_axis(dis, axis, &mut max_correction);
                let name = ffi::string_from_field(std::slice::from_raw_parts(name, FIELD));
                params.axes.push((!name.is_empty()).then(|| AxisDistortion {
                    kind: name.as_str().into(),
                    records: Vec::new(),
                    max_correction,
                }));
            }
            for index in 0..native::wcsr_dis_records(dis) {
                let (mut axis, mut is_float, mut integer, mut number) = (0, 0, 0, 0.0);
                let field = native::wcsr_dis_record(
                    dis,
                    index,
                    &mut axis,
                    &mut is_float,
                    &mut integer,
                    &mut number,
                );
                let record = Record {
                    field: ffi::status_text(field),
                    value: if is_float == 0 {
                        integer.into()
                    } else {
                        number.into()
                    },
                };
                let axis = usize::try_from(axis - 1).ok();
                if let Some(Some(function)) = axis.and_then(|axis| params.axes.get_mut(axis)) {
                    function.records.push(record);
                }
            }
            Some(params)
        }
    }
}

impl Wcs {
    /// The distortion before the matrix, for example SIP, or `None`.
    ///
    /// The result is a copy. Offsets in it are FITS pixel coordinates, where
    /// the first pixel center is 1.
    #[doc(alias = "dispre")]
    #[must_use]
    pub fn prior_distortion(&self) -> Option<DistortionParams> {
        linear::read_distortion(self.lin_ptr(), Stage::Prior)
    }

    /// The distortion after the matrix, for example TPV or TNX, or `None`.
    ///
    /// The `PVi_ma` keywords of TPV appear here as `TPV.m` records.
    #[doc(alias = "disseq")]
    #[must_use]
    pub fn sequent_distortion(&self) -> Option<DistortionParams> {
        linear::read_distortion(self.lin_ptr(), Stage::Sequent)
    }

    /// Size of the distortion in pixels over a part of the image. Wraps
    /// `linwarp`.
    ///
    /// `domain` has one element per axis, in pixel coordinates with the given
    /// origin. Without distortion the number of samples and all measures are
    /// zero.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for a domain that does not fit the
    /// axes or has too many samples, and [`Error::Library`] if WCSLIB fails.
    #[doc(alias = "linwarp")]
    pub fn distortion_statistics(
        &self,
        domain: &[Domain],
        origin: PixelOrigin,
    ) -> Result<DistortionStatistics, Error> {
        linear::warp(self.lin_ptr(), domain, origin)
    }

    /// Write the distortions of this value as TPD records in headers, instead
    /// of the form of SIP or TPV. Wraps `dishdo`.
    ///
    /// The setting is not copied by [`Clone`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if a polynomial cannot be written as TPD.
    #[doc(alias = "dishdo")]
    pub fn write_distortion_as_tpd(&mut self) -> Result<(), Error> {
        let mut error = ShimError::new();
        // SAFETY: self owns a struct that is set up, borrowed exclusively.
        let status = unsafe { native::wcsr_wcs_use_tpd(self.as_call_ptr(), &mut error) };
        check("dishdo", status, error)
    }

    /// The `struct linprm` inside the `struct wcsprm`.
    pub(crate) fn lin_ptr(&self) -> *const c_void {
        // SAFETY: self owns a struct that is set up.
        unsafe { native::wcsr_wcs_lin(self.as_ptr()) }
    }
}

/// How to sample a [`Domain`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sampling {
    /// Distance between samples.
    Step(f64),
    /// Number of samples from the start to the end.
    Points(u32),
}

/// Range of coordinates on one axis for distortion statistics.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Domain {
    /// First coordinate.
    pub start: f64,
    /// Last coordinate, not less than `start`.
    pub end: f64,
    /// Position of the samples in between.
    pub sampling: Sampling,
}

impl Domain {
    /// Sample the range at each integer distance from `start`.
    #[must_use]
    pub fn new(start: f64, end: f64) -> Self {
        Self {
            start,
            end,
            sampling: Sampling::Step(1.0),
        }
    }

    /// Change the sampling.
    #[must_use]
    pub fn sampled(self, sampling: Sampling) -> Self {
        Self { sampling, ..self }
    }

    /// The step for WCSLIB and an upper limit of the number of samples.
    fn step(&self) -> Result<(f64, f64), Error> {
        let span = self.end - self.start;
        let (step, samples) = match self.sampling {
            // A step beyond the end gives one sample.
            _ if span == 0.0 => (1.0, 1.0),
            Sampling::Points(1) => (2.0 * span, 1.0),
            Sampling::Points(points) => (span / (f64::from(points) - 1.0), f64::from(points)),
            Sampling::Step(step) => (step, span / step + 2.0),
        };
        let advances = |from: f64| from + step > from;
        if span >= 0.0
            && samples >= 1.0
            && step.is_finite()
            && advances(self.start)
            && advances(self.end)
        {
            Ok((step, samples))
        } else {
            Err(Error::InvalidArgument(
                "a domain for distortion statistics is empty or cannot be sampled",
            ))
        }
    }
}

/// Size of a distortion, from the difference between distorted and
/// undistorted coordinates at each sample.
#[derive(Debug, Clone, PartialEq)]
pub struct DistortionStatistics {
    /// Number of samples.
    pub samples: usize,
    /// Measures of each axis.
    pub axes: Vec<DistortionMeasures>,
    /// Measures of the length of the displacement over all axes.
    pub total: DistortionMeasures,
}

/// Measures of a set of displacements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DistortionMeasures {
    /// Largest absolute value.
    pub max: f64,
    /// Mean value.
    pub mean: f64,
    /// Root mean square deviation from the mean.
    pub rms: f64,
}

/// Output of `linwarp` and `diswarp`, with the total after the axes.
pub(crate) struct RawStatistics {
    pub(crate) samples: c_int,
    pub(crate) max: Vec<f64>,
    pub(crate) mean: Vec<f64>,
    pub(crate) rms: Vec<f64>,
}

/// Check `domain`, let `call` compute the measures for its start, end and
/// step, and convert them. `offset` is added to the coordinates.
pub(crate) fn sample(
    domain: &[Domain],
    naxis: usize,
    offset: f64,
    call: impl FnOnce(&[f64], &[f64], &[f64], &mut RawStatistics) -> Result<(), Error>,
) -> Result<DistortionStatistics, Error> {
    if domain.len() != naxis {
        return Err(Error::InvalidArgument("expected one domain per axis"));
    }
    let mut steps = Vec::with_capacity(naxis);
    let mut samples = 1.0;
    let shifted = |axis: &Domain| Domain {
        start: axis.start + offset,
        end: axis.end + offset,
        ..*axis
    };
    let domain: Vec<Domain> = domain.iter().map(shifted).collect();
    for axis in &domain {
        let (step, count) = axis.step()?;
        steps.push(step);
        samples *= count;
    }
    if samples > f64::from(c_int::MAX) {
        return Err(Error::InvalidArgument("the domain has too many samples"));
    }
    let start: Vec<f64> = domain.iter().map(|axis| axis.start).collect();
    let end: Vec<f64> = domain.iter().map(|axis| axis.end).collect();
    let mut raw = RawStatistics {
        samples: 0,
        max: vec![0.0; naxis + 1],
        mean: vec![0.0; naxis + 1],
        rms: vec![0.0; naxis + 1],
    };
    call(&start, &end, &steps, &mut raw)?;
    let measures = |index: usize| DistortionMeasures {
        max: raw.max[index],
        mean: raw.mean[index],
        rms: raw.rms[index],
    };
    Ok(DistortionStatistics {
        samples: usize::try_from(raw.samples).unwrap_or_default(),
        axes: (0..naxis).map(measures).collect(),
        total: measures(naxis),
    })
}

/// Turn a status of `dis.h` into a result.
fn check(function: &'static str, status: c_int, error: ShimError) -> Result<(), Error> {
    if status == 0 {
        return Ok(());
    }
    // SAFETY: the shim accepts any integer and returns a static text or null.
    let (kind, text) = unsafe {
        (
            ErrorKind::from_shim(native::wcsr_dis_kind(status)),
            ffi::status_text(native::wcsr_dis_text(status)),
        )
    };
    Err(error
        .into_library_error(function, kind, status, &text)
        .into())
}

/// Distortions of one [`Stage`] that are ready to evaluate. Wraps a
/// `struct disprm` after `disset`.
///
/// Coordinates are those of the stage: FITS pixel coordinates, where the
/// first pixel center is 1, for a prior distortion and intermediate pixel
/// coordinates for a sequent one.
///
/// As for [`Wcs`], give each thread a clone.
#[doc(alias = "disprm")]
pub struct Distortion {
    native: NonNull<c_void>,
    stage: Stage,
}

// SAFETY: the value owns its struct, which has no ties to a thread.
unsafe impl Send for Distortion {}

impl Distortion {
    /// Set up the distortions that `params` describes. Wraps `disinit`
    /// and `disset`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for names that do not fit
    /// WCSLIB's fields, and [`Error::Library`] with WCSLIB's message for
    /// parameters that do not describe a distortion.
    #[doc(alias = "disinit")]
    #[doc(alias = "disset")]
    pub fn new(params: &DistortionParams) -> Result<Self, Error> {
        ffi::init()?;
        // Prepare all text first, so that nothing returns early below.
        let mut records = Vec::new();
        let mut names = Vec::new();
        for (axis, function) in params.axes.iter().enumerate() {
            let Some(function) = function else { continue };
            let axis = linear::count(axis)?;
            let name = ffi::field_from_str::<FIELD>(function.kind.as_str())?;
            names.push((axis, name, function.max_correction));
            for record in &function.records {
                let field = ffi::field_from_str::<FIELD>(&record.field)?;
                records.push((axis, field, record.value));
            }
        }

        let naxis = linear::count(params.axes.len())?;
        if naxis == 0 {
            return Err(Error::InvalidArgument("a distortion needs an axis"));
        }
        // WCSLIB copies the record array, so keep it allocated if empty.
        let capacity = linear::count(records.len().max(1))?;
        let mut native = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: the shim initializes a new struct and stores it.
        let status = unsafe { native::wcsr_dis_new(naxis, capacity, &mut native, &mut error) };
        check("disinit", status, error)?;
        let distortion = Self {
            native: NonNull::new(native).ok_or(Error::Allocation)?,
            stage: params.stage,
        };

        let dis = distortion.native.as_ptr();
        let keyword = match params.stage {
            Stage::Prior => c"DP",
            Stage::Sequent => c"DQ",
        };
        let mut error = ShimError::new();
        // SAFETY: the axes exist, the texts have FIELD characters with a
        // terminator, and the shim keeps within the allocated records.
        let status = unsafe {
            for (axis, name, max_correction) in &names {
                native::wcsr_dis_set_axis(dis, *axis, name.as_ptr(), *max_correction);
            }
            native::wcsr_dis_set_total(dis, params.max_correction);
            for (axis, field, value) in &records {
                let (is_float, integer) = match value {
                    RecordValue::Integer(integer) => (0, *integer),
                    RecordValue::Float(_) => (1, 0),
                };
                native::wcsr_dis_add_record(
                    dis,
                    keyword.as_ptr(),
                    *axis,
                    field.as_ptr(),
                    is_float,
                    integer,
                    value.as_f64(),
                );
            }
            native::wcsr_dis_set(dis, &mut error)
        };
        check("disset", status, error)?;
        Ok(distortion)
    }

    /// The description of the distortions.
    #[must_use]
    pub fn params(&self) -> DistortionParams {
        // SAFETY: self owns an initialized struct.
        unsafe { DistortionParams::read(self.as_ptr(), self.stage) }
            .unwrap_or_else(|| DistortionParams::new(self.stage, 0))
    }

    /// Place in the chain of transformations.
    #[must_use]
    pub fn stage(&self) -> Stage {
        self.stage
    }

    /// Number of axes.
    #[must_use]
    pub fn naxis(&self) -> usize {
        // SAFETY: self owns an initialized struct.
        let naxis = unsafe { native::wcsr_dis_naxis(self.as_ptr()) };
        usize::try_from(naxis).unwrap_or_default()
    }

    /// Apply the distortion, in the direction from pixel to world. Wraps
    /// `disp2x`.
    ///
    /// `coords` holds [`naxis`](Self::naxis) values per row. A row is
    /// invalid if its input or its result is not finite.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for an incomplete row and
    /// [`Error::Library`] if WCSLIB fails the whole batch.
    #[doc(alias = "disp2x")]
    pub fn distort(&self, coords: &[f64]) -> Result<Coordinates, Error> {
        linear::allocate(coords, self.naxis(), |output, status| {
            self.distort_into(coords, output, status)
        })
    }

    /// Remove the distortion, by iteration. Wraps `disx2p`.
    ///
    /// All axes of a row that does not converge are flagged.
    ///
    /// # Errors
    ///
    /// As for [`Self::distort`].
    #[doc(alias = "disx2p")]
    pub fn undistort(&self, coords: &[f64]) -> Result<Coordinates, Error> {
        linear::allocate(coords, self.naxis(), |output, status| {
            self.undistort_into(coords, output, status)
        })
    }

    /// As [`Self::distort`], writing into slices of the caller.
    ///
    /// `output` has the length of `coords`, `status` one element per row.
    ///
    /// # Errors
    ///
    /// As for [`Self::distort`], and [`Error::InvalidArgument`] if an
    /// output slice has the wrong length.
    #[doc(alias = "disp2x")]
    pub fn distort_into(
        &self,
        coords: &[f64],
        output: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(coords, output, status, false)
    }

    /// As [`Self::undistort`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::distort_into`].
    #[doc(alias = "disx2p")]
    pub fn undistort_into(
        &self,
        coords: &[f64],
        output: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(coords, output, status, true)
    }

    fn transform(
        &self,
        coords: &[f64],
        output: &mut [f64],
        status: &mut [Status],
        inverse: bool,
    ) -> Result<(), Error> {
        let name = if inverse { "disx2p" } else { "disp2x" };
        linear::for_chunks(coords, output, status, self.naxis(), |chunk| {
            let mut error = ShimError::new();
            // SAFETY: the pointers are to chunk.rows rows. The value is
            // not Sync, so no other call uses the struct.
            let result = unsafe {
                native::wcsr_dis_transform(
                    self.as_ptr(),
                    c_int::from(inverse),
                    chunk.rows,
                    chunk.input,
                    chunk.output,
                    chunk.status,
                    &mut error,
                )
            };
            check(name, result, error)
        })
    }

    /// Size of the distortion over a range of coordinates. Wraps
    /// `diswarp`.
    ///
    /// The measures have the unit of the coordinates.
    ///
    /// # Errors
    ///
    /// As for [`Wcs::distortion_statistics`].
    #[doc(alias = "diswarp")]
    pub fn statistics(&self, domain: &[Domain]) -> Result<DistortionStatistics, Error> {
        sample(domain, self.naxis(), 0.0, |start, end, step, output| {
            let mut error = ShimError::new();
            // SAFETY: the input arrays have naxis and the output arrays
            // naxis + 1 values.
            let status = unsafe {
                native::wcsr_dis_warp(
                    self.as_ptr(),
                    start.as_ptr(),
                    end.as_ptr(),
                    step.as_ptr(),
                    &mut output.samples,
                    output.max.as_mut_ptr(),
                    output.mean.as_mut_ptr(),
                    output.rms.as_mut_ptr(),
                    &mut error,
                )
            };
            check("diswarp", status, error)
        })
    }

    /// WCSLIB's printout of all members, for diagnosis. Wraps `disprt`.
    ///
    /// The text contains memory addresses and changes between versions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if WCSLIB cannot allocate the text.
    #[doc(alias = "disprt")]
    pub fn describe(&self) -> Result<String, Error> {
        // SAFETY: self owns an initialized struct, and capture holds the
        // print lock.
        let ((), text) = ffi::capture(|| unsafe { native::wcsr_dis_print(self.as_ptr()) })?;
        Ok(text)
    }

    /// The owned `struct disprm`.
    pub(crate) fn as_ptr(&self) -> *const c_void {
        self.native.as_ptr()
    }
}

impl Clone for Distortion {
    /// Wraps `discpy` and `disset`.
    fn clone(&self) -> Self {
        let mut native = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: the shim copies a valid struct and stores the copy.
        let status = unsafe { native::wcsr_dis_copy(self.as_ptr(), &mut native, &mut error) };
        match (check("discpy", status, error), NonNull::new(native)) {
            (Ok(()), Some(native)) => Self {
                native,
                stage: self.stage,
            },
            (result, _) => panic!("could not copy the distortion: {result:?}"),
        }
    }
}

impl Drop for Distortion {
    fn drop(&mut self) {
        // SAFETY: self is the only owner of the struct.
        unsafe { native::wcsr_dis_free(self.native.as_ptr()) }
    }
}

impl fmt::Debug for Distortion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Distortion").field(&self.params()).finish()
    }
}

mod native {
    use super::{ShimError, c_char, c_int, c_void};

    unsafe extern "C" {
        pub fn wcsr_dis_kind(status: c_int) -> c_int;
        pub fn wcsr_dis_text(status: c_int) -> *const c_char;
        pub fn wcsr_dis_naxis(dis: *const c_void) -> c_int;
        pub fn wcsr_dis_records(dis: *const c_void) -> c_int;
        pub fn wcsr_dis_total(dis: *const c_void) -> f64;
        pub fn wcsr_dis_axis(dis: *const c_void, axis: c_int, maximum: *mut f64) -> *const c_char;
        pub fn wcsr_dis_record(
            dis: *const c_void,
            index: c_int,
            axis: *mut c_int,
            is_float: *mut c_int,
            integer: *mut c_int,
            number: *mut f64,
        ) -> *const c_char;
        pub fn wcsr_wcs_use_tpd(wcs: *mut c_void, error: *mut ShimError) -> c_int;
        pub fn wcsr_wcs_lin(wcs: *const c_void) -> *const c_void;
        pub fn wcsr_dis_new(
            naxis: c_int,
            records: c_int,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_dis_copy(
            source: *const c_void,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_dis_free(dis: *mut c_void);
        pub fn wcsr_dis_set_axis(dis: *mut c_void, axis: c_int, name: *const c_char, maximum: f64);
        pub fn wcsr_dis_set_total(dis: *mut c_void, maximum: f64);
        pub fn wcsr_dis_add_record(
            dis: *mut c_void,
            keyword: *const c_char,
            axis: c_int,
            field: *const c_char,
            is_float: c_int,
            integer: c_int,
            number: f64,
        );
        pub fn wcsr_dis_set(dis: *mut c_void, error: *mut ShimError) -> c_int;
        pub fn wcsr_dis_transform(
            dis: *const c_void,
            inverse: c_int,
            count: c_int,
            input: *const f64,
            output: *mut f64,
            row_status: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_dis_warp(
            dis: *const c_void,
            start: *const f64,
            end: *const f64,
            step: *const f64,
            samples: *mut c_int,
            max: *mut f64,
            mean: *mut f64,
            rms: *mut f64,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_dis_print(dis: *const c_void);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    unsafe extern "C" {
        fn wcshdo(
            ctrl: c_int,
            wcs: *mut c_void,
            count: *mut c_int,
            header: *mut *mut c_char,
        ) -> c_int;
        fn wcsdealloc(data: *mut c_void);
    }

    /// `WCSHDO_all | WCSHDO_P17`.
    const FULL_PRECISION: c_int = 0xFF | 0x2_0000;

    fn write(wcs: &Wcs) -> Vec<[u8; 80]> {
        let (mut count, mut header) = (0, ptr::null_mut());
        // SAFETY: the WCS is set up. WCSLIB allocates count cards, which are
        // copied before they are released.
        unsafe {
            assert_eq!(
                wcshdo(FULL_PRECISION, wcs.as_call_ptr(), &mut count, &mut header),
                0
            );
            let cards = std::slice::from_raw_parts(header.cast(), count as usize).to_vec();
            wcsdealloc(header.cast());
            cards
        }
    }

    fn read(latitude_first: bool, code: &str, more: &[&str]) -> Wcs {
        let (ctype, crval) = if latitude_first {
            (["DEC-", "RA--"], [-30.0, 150.0])
        } else {
            (["RA--", "DEC-"], [150.0, -30.0])
        };
        let mut cards = vec![
            format!("CTYPE1  = '{}-{code}'", ctype[0]),
            format!("CTYPE2  = '{}-{code}'", ctype[1]),
            format!("CRVAL1  = {:.1}", crval[0]),
            format!("CRVAL2  = {:.1}", crval[1]),
        ];
        let linear = ["CRPIX1  = 50.0", "CRPIX2  = 50.0", "CD1_1   = -0.01"];
        let all = linear.iter().chain(&["CD2_2   = 0.01"]).chain(more);
        cards.extend(all.map(|&card| card.to_owned()));
        let cards: Vec<_> = cards
            .iter()
            .map(|text| {
                let mut card = [b' '; 80];
                card[..text.len()].copy_from_slice(text.as_bytes());
                card
            })
            .collect();
        Wcs::from_fits_cards(&cards).unwrap()
    }

    fn names(cards: &[[u8; 80]], keyword: &str) -> bool {
        cards
            .iter()
            .any(|card| card.starts_with(keyword.as_bytes()))
    }

    #[test]
    fn written_headers_keep_the_distortion() {
        let general_tpv = [
            "CQDIS1  = 'TPV'",
            "DQ1     = 'NAXES: 2'",
            "DQ1     = 'TPV.0: 0.1'",
            "DQ1     = 'TPV.4: 0.5'",
            "CQDIS2  = 'TPV'",
            "DQ2     = 'NAXES: 2'",
            "DQ2     = 'AXIS.1: 2'",
            "DQ2     = 'AXIS.2: 1'",
            "DQ2     = 'TPV.1: 1.0'",
        ];
        let sip = ["A_2_0   = 1.0E-3", "B_2_0   = 1.0E-3"];
        let both = ["PV1_4   = 0.1", sip[0], sip[1]];
        for (latitude_first, code, more, native) in [
            (false, "TAN", &sip[..], "A_2_0"),
            (false, "TPV", &both[..1], "PV1_4"),
            // A missing TPV.1 is zero, a missing PV1_1 is one.
            (false, "TAN", &general_tpv[..], "PV1_1"),
            (false, "TPU", &both[..1], "CPDIS1"),
            (false, "TPV", &both[..], "CPDIS1"),
            (true, "TPV", &both[..], "CPDIS1"),
        ] {
            let mut wcs = read(latitude_first, code, more);
            let pixel = [20.0, 30.0];
            let expected = wcs
                .pixel_to_world(&pixel, PixelOrigin::FitsOneBased)
                .unwrap();
            let cards = write(&wcs);
            assert!(names(&cards, native), "{code} {native}");
            wcs.write_distortion_as_tpd().unwrap();
            let translated = write(&wcs);
            assert!(!names(&translated, "A_2_0") && !names(&translated, "PV1_"));
            assert!(names(&translated, "CPDIS1") || names(&translated, "CQDIS1"));
            for cards in [cards, translated] {
                let again = Wcs::from_fits_cards(&cards).unwrap();
                let actual = again
                    .pixel_to_world(&pixel, PixelOrigin::FitsOneBased)
                    .unwrap();
                for (actual, expected) in actual.values().iter().zip(expected.values()) {
                    assert!((actual - expected).abs() < 1e-12, "{code} {native}");
                }
            }
        }
    }
}
