//! The linear part of a WCS: pixel to intermediate world coordinates. Wraps
//! `lin.h`.
//!
//! The first step from pixel to world coordinates subtracts the reference
//! pixel `CRPIXj`, multiplies with the matrix `PCi_j` and scales with `CDELTi`
//! ([WCS Paper I](https://doi.org/10.1051/0004-6361:20021326)). [`Linear`] does
//! this step alone, for any number of axes, in both directions. It can include
//! the distortions of [`distortion`](crate::distortion).
//!
//! ```
//! use wcslib_rust::{PixelOrigin, linear::Linear};
//!
//! // Two axes, rotated by 90 degrees, with 0.5 units per pixel.
//! let linear = Linear::new(&[10.0, 20.0], &[0.0, -1.0, 1.0, 0.0], &[0.5, 0.5])?;
//!
//! let world = linear.pixel_to_intermediate(&[11.0, 22.0], PixelOrigin::FitsOneBased)?;
//! assert_eq!(world.coords, [-1.0, 0.5]);
//!
//! let pixel = linear.intermediate_to_pixel(&world.coords, PixelOrigin::FitsOneBased)?;
//! assert_eq!(pixel.coords, [11.0, 22.0]);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! The intermediate world coordinates of a `Wcs` are also available from
//! [`Wcs::pixel_to_world_steps`]. [`Wcs::to_linear`] extracts the linear part.

use std::ffi::{c_char, c_int, c_void};
use std::fmt;
use std::ptr::{self, NonNull};

#[cfg(wcslib_fixes)]
use crate::distortion::Distortion;
use crate::distortion::{DistortionParams, Stage};
use crate::error::{Error, ErrorKind};
use crate::ffi::{self, ShimError};
use crate::params::slice;
use crate::wcs::{Coordinates, PixelOrigin, Wcs};

/// Rows in one call into the shim.
const CHUNK: usize = 1 << 20;

/// A linear transformation with optional distortions. Wraps a
/// `struct linprm` after `linset`.
///
/// As for [`Wcs`], a value can move to another thread but not be shared. Give
/// each thread a clone.
#[doc(alias = "linprm")]
pub struct Linear {
    native: NonNull<c_void>,
}

// SAFETY: the value owns its struct, which has no ties to a thread.
unsafe impl Send for Linear {}

impl Linear {
    /// Set up the transformation. Wraps `lininit` and `linset`.
    ///
    /// `crpix` is the reference pixel in FITS pixel coordinates, where the
    /// first pixel center is 1. `pc` is the matrix in row-major order, with one
    /// row per world axis, and `cdelt` the scale of each world axis. For a
    /// `CD` matrix pass it as `pc`, with `cdelt` 1.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the lengths do not match or a
    /// value is not finite, and [`Error::Library`] for a singular matrix or
    /// more axes than WCSLIB supports. An unmodified WCSLIB 8.10 recognizes a
    /// singular matrix only by a row of zeros, the bundled one also by rows that
    /// are linearly dependent within rounding error.
    #[doc(alias = "lininit")]
    #[doc(alias = "linset")]
    pub fn new(crpix: &[f64], pc: &[f64], cdelt: &[f64]) -> Result<Self, Error> {
        ffi::init()?;
        let naxis = crpix.len();
        if naxis == 0 || cdelt.len() != naxis || naxis.checked_mul(naxis) != Some(pc.len()) {
            return Err(Error::InvalidArgument(
                "the lengths of crpix, pc and cdelt do not match",
            ));
        }
        if ![crpix, pc, cdelt]
            .into_iter()
            .flatten()
            .all(|value| value.is_finite())
        {
            return Err(Error::InvalidArgument("a parameter is not finite"));
        }
        let mut native = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: the shim copies naxis or naxis * naxis values into a new
        // struct and stores it.
        let status = unsafe {
            native::wcsr_lin_new(
                count(naxis)?,
                crpix.as_ptr(),
                pc.as_ptr(),
                cdelt.as_ptr(),
                &mut native,
                &mut error,
            )
        };
        check("linset", status, error)?;
        let native = NonNull::new(native).ok_or(Error::Allocation)?;
        Ok(Self { native })
    }

    /// Insert `distortion` at its stage, in place of any other. Wraps
    /// `lindist`.
    ///
    /// ```
    /// use wcslib_rust::PixelOrigin;
    /// use wcslib_rust::distortion::*;
    /// use wcslib_rust::linear::Linear;
    ///
    /// let mut params = DistortionParams::new(Stage::Prior, 2);
    /// params.axes[1] = Some(
    ///     AxisDistortion::new(DistortionKind::Tpd)
    ///         .with("NAXES", 2)
    ///         .with("AXIS.1", 2)
    ///         .with("AXIS.2", 1)
    ///         .with("TPD.FWD.4", 0.001),
    /// );
    /// let linear = Linear::new(&[0.0, 0.0], &[1.0, 0.0, 0.0, 1.0], &[2.0, 2.0])?
    ///     .with_distortion(Distortion::new(&params)?)?;
    /// let world = linear.pixel_to_intermediate(&[5.0, 10.0], PixelOrigin::FitsOneBased)?;
    /// assert_eq!(world.coords, [10.0, 20.2]);
    /// # Ok::<(), wcslib_rust::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the numbers of axes differ, and
    /// [`Error::Library`] if WCSLIB cannot set up the result.
    #[cfg(wcslib_fixes)]
    #[doc(alias = "lindist")]
    #[allow(
        clippy::needless_pass_by_value,
        reason = "the distortion becomes a part of the transformation"
    )]
    pub fn with_distortion(self, distortion: Distortion) -> Result<Self, Error> {
        if distortion.naxis() != self.naxis() {
            return Err(Error::InvalidArgument(
                "the distortion has a different number of axes",
            ));
        }
        let mut error = ShimError::new();
        // SAFETY: both structs are valid and self is owned. The shim copies
        // the distortion, so each value frees its own memory.
        let status = unsafe {
            native::wcsr_lin_attach(
                self.native.as_ptr(),
                distortion.stage().sequence(),
                distortion.as_ptr(),
                &mut error,
            )
        };
        check("lindist", status, error)?;
        Ok(self)
    }

    /// Number of axes.
    #[must_use]
    pub fn naxis(&self) -> usize {
        // SAFETY: self owns an initialized struct.
        naxis_of(self.native.as_ptr())
    }

    /// Reference pixel in FITS pixel coordinates.
    #[must_use]
    pub fn crpix(&self) -> &[f64] {
        // SAFETY: the struct holds naxis values. They do not change.
        unsafe { slice(native::wcsr_lin_crpix(self.native.as_ptr()), self.naxis()) }
    }

    /// Matrix in row-major order.
    #[must_use]
    pub fn pc(&self) -> &[f64] {
        let naxis = self.naxis();
        // SAFETY: the struct holds naxis * naxis values. They do not change.
        unsafe { slice(native::wcsr_lin_pc(self.native.as_ptr()), naxis * naxis) }
    }

    /// Scale of each world axis.
    #[must_use]
    pub fn cdelt(&self) -> &[f64] {
        // SAFETY: the struct holds naxis values. They do not change.
        unsafe { slice(native::wcsr_lin_cdelt(self.native.as_ptr()), self.naxis()) }
    }

    /// Whether the transformation has no distortions.
    #[doc(alias = "affine")]
    #[must_use]
    pub fn is_affine(&self) -> bool {
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_lin_is_affine(self.native.as_ptr()) != 0 }
    }

    /// The distortion before the matrix, or `None`.
    #[doc(alias = "dispre")]
    #[must_use]
    pub fn prior_distortion(&self) -> Option<DistortionParams> {
        read_distortion(self.native.as_ptr(), Stage::Prior)
    }

    /// The distortion after the matrix, or `None`.
    #[doc(alias = "disseq")]
    #[must_use]
    pub fn sequent_distortion(&self) -> Option<DistortionParams> {
        read_distortion(self.native.as_ptr(), Stage::Sequent)
    }

    /// Transform pixel to intermediate world coordinates. Wraps `linp2x`.
    ///
    /// `pixels` holds [`naxis`](Self::naxis) values per row. A row is invalid
    /// if its input or its result is not finite.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for an incomplete row and
    /// [`Error::Library`] if WCSLIB fails the whole batch.
    #[doc(alias = "linp2x")]
    pub fn pixel_to_intermediate(
        &self,
        pixels: &[f64],
        origin: PixelOrigin,
    ) -> Result<Coordinates, Error> {
        allocate(pixels, self.naxis(), |output, status| {
            self.pixel_to_intermediate_into(pixels, origin, output, status)
        })
    }

    /// Transform intermediate world to pixel coordinates. Wraps `linx2p`.
    ///
    /// With a distortion, all axes of a row whose iteration does not converge
    /// are flagged.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_intermediate`].
    #[doc(alias = "linx2p")]
    pub fn intermediate_to_pixel(
        &self,
        world: &[f64],
        origin: PixelOrigin,
    ) -> Result<Coordinates, Error> {
        allocate(world, self.naxis(), |output, status| {
            self.intermediate_to_pixel_into(world, origin, output, status)
        })
    }

    /// As [`Self::pixel_to_intermediate`], writing into slices of the caller.
    ///
    /// `world` has the length of `pixels`, `status` one element per row.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_intermediate`], and [`Error::InvalidArgument`]
    /// if an output slice has the wrong length.
    #[doc(alias = "linp2x")]
    pub fn pixel_to_intermediate_into(
        &self,
        pixels: &[f64],
        origin: PixelOrigin,
        world: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(pixels, origin, world, status, false)
    }

    /// As [`Self::intermediate_to_pixel`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_intermediate_into`].
    #[doc(alias = "linx2p")]
    pub fn intermediate_to_pixel_into(
        &self,
        world: &[f64],
        origin: PixelOrigin,
        pixels: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(world, origin, pixels, status, true)
    }

    fn transform(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        output: &mut [f64],
        status: &mut [u32],
        inverse: bool,
    ) -> Result<(), Error> {
        let name = if inverse { "linx2p" } else { "linp2x" };
        for_chunks(input, output, status, self.naxis(), |chunk| {
            let mut error = ShimError::new();
            // SAFETY: the pointers are to chunk.rows rows. The value is not
            // Sync, so no other call uses the struct.
            let result = unsafe {
                native::wcsr_lin_transform(
                    self.native.as_ptr(),
                    c_int::from(inverse),
                    chunk.rows,
                    origin.offset(),
                    chunk.input,
                    chunk.output,
                    chunk.status,
                    &mut error,
                )
            };
            check(name, result, error)
        })
    }

    /// Size of the distortion in pixels over a part of the image. Wraps
    /// `linwarp`.
    ///
    /// # Errors
    ///
    /// As for [`Wcs::distortion_statistics`].
    #[doc(alias = "linwarp")]
    pub fn distortion_statistics(
        &self,
        domain: &[Domain],
        origin: PixelOrigin,
    ) -> Result<WarpStatistics, Error> {
        warp(self.native.as_ptr(), domain, origin)
    }

    /// WCSLIB's printout of all members, for diagnosis. Wraps `linprt`.
    ///
    /// The text contains memory addresses and changes between versions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if WCSLIB cannot allocate the text.
    #[doc(alias = "linprt")]
    pub fn describe(&self) -> Result<String, Error> {
        // SAFETY: self owns an initialized struct, and capture holds the
        // print lock.
        let ((), text) = ffi::capture(|| unsafe { native::wcsr_lin_print(self.native.as_ptr()) })?;
        Ok(text)
    }

    /// Copy a valid `struct linprm` and set up the copy.
    ///
    /// # Safety
    ///
    /// `source` must point to an initialized struct.
    unsafe fn copy_from_ptr(source: *const c_void) -> Result<Self, Error> {
        let mut native = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: guaranteed by the caller. The shim stores the copy.
        let status = unsafe { native::wcsr_lin_copy(source, &mut native, &mut error) };
        check("lincpy", status, error)?;
        let native = NonNull::new(native).ok_or(Error::Allocation)?;
        Ok(Self { native })
    }
}

impl Clone for Linear {
    /// Wraps `lincpy` and `linset`.
    fn clone(&self) -> Self {
        // SAFETY: self owns an initialized struct.
        match unsafe { Self::copy_from_ptr(self.native.as_ptr()) } {
            Ok(copy) => copy,
            Err(error) => panic!("could not copy the linear transformation: {error}"),
        }
    }
}

impl Drop for Linear {
    fn drop(&mut self) {
        // SAFETY: self is the only owner of the struct.
        unsafe { native::wcsr_lin_free(self.native.as_ptr()) }
    }
}

impl fmt::Debug for Linear {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Linear")
            .field("crpix", &self.crpix())
            .field("pc", &self.pc())
            .field("cdelt", &self.cdelt())
            .field("prior_distortion", &self.prior_distortion())
            .field("sequent_distortion", &self.sequent_distortion())
            .finish()
    }
}

impl Wcs {
    /// Copy the linear part with its distortions. Wraps `lincpy`.
    ///
    /// The values are the normalized ones, see [`Wcs`].
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate or set up the copy.
    #[doc(alias = "lincpy")]
    pub fn to_linear(&self) -> Result<Linear, Error> {
        // SAFETY: the struct inside self is initialized.
        unsafe { Linear::copy_from_ptr(self.lin_ptr()) }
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
pub struct WarpStatistics {
    /// Number of samples.
    pub samples: usize,
    /// Measures of each axis.
    pub axes: Vec<WarpMeasures>,
    /// Measures of the length of the displacement over all axes.
    pub total: WarpMeasures,
}

/// Measures of a set of displacements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WarpMeasures {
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
) -> Result<WarpStatistics, Error> {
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
    let measures = |index: usize| WarpMeasures {
        max: raw.max[index],
        mean: raw.mean[index],
        rms: raw.rms[index],
    };
    Ok(WarpStatistics {
        samples: usize::try_from(raw.samples).unwrap_or_default(),
        axes: (0..naxis).map(measures).collect(),
        total: measures(naxis),
    })
}

/// Statistics of the distortions in the initialized `struct linprm`.
pub(crate) fn warp(
    lin: *const c_void,
    domain: &[Domain],
    origin: PixelOrigin,
) -> Result<WarpStatistics, Error> {
    sample(
        domain,
        naxis_of(lin),
        origin.offset(),
        |start, end, step, output| {
            let mut error = ShimError::new();
            // SAFETY: the callers pass a valid struct. The input arrays have
            // naxis and the output arrays naxis + 1 values.
            let status = unsafe {
                native::wcsr_lin_warp(
                    lin,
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
            check("linwarp", status, error)
        },
    )
}

/// The distortion of the initialized `struct linprm` at `stage`.
pub(crate) fn read_distortion(lin: *const c_void, stage: Stage) -> Option<DistortionParams> {
    // SAFETY: the callers pass a valid struct, whose distortions are null or
    // initialized.
    unsafe { DistortionParams::read(native::wcsr_lin_distortion(lin, stage.sequence()), stage) }
}

fn naxis_of(lin: *const c_void) -> usize {
    // SAFETY: the callers pass a valid struct.
    usize::try_from(unsafe { native::wcsr_lin_naxis(lin) }).unwrap_or_default()
}

/// Convert a number of elements for WCSLIB.
pub(crate) fn count(count: usize) -> Result<c_int, Error> {
    c_int::try_from(count).map_err(|_| Error::InvalidArgument("too many elements for WCSLIB"))
}

/// Allocate output for `input` and fill it with `fill`.
pub(crate) fn allocate(
    input: &[f64],
    naxis: usize,
    fill: impl FnOnce(&mut [f64], &mut [u32]) -> Result<(), Error>,
) -> Result<Coordinates, Error> {
    let mut coords = vec![0.0; input.len()];
    let mut status = vec![0; input.len() / naxis.max(1)];
    fill(&mut coords, &mut status)?;
    Ok(Coordinates { coords, status })
}

/// Part of a batch for one call into the shim.
pub(crate) struct Chunk {
    pub(crate) rows: c_int,
    pub(crate) input: *const f64,
    pub(crate) output: *mut f64,
    pub(crate) status: *mut c_int,
}

/// Check the lengths of a batch and pass it to `call` in chunks of rows.
pub(crate) fn for_chunks(
    input: &[f64],
    output: &mut [f64],
    status: &mut [u32],
    naxis: usize,
    mut call: impl FnMut(Chunk) -> Result<(), Error>,
) -> Result<(), Error> {
    if !input.len().is_multiple_of(naxis) {
        return Err(Error::InvalidArgument(
            "the input is not a whole number of coordinate rows",
        ));
    }
    if output.len() != input.len() || status.len() != input.len() / naxis {
        return Err(Error::InvalidArgument(
            "an output slice does not match the length of the input",
        ));
    }
    let coords = input
        .chunks(CHUNK * naxis)
        .zip(output.chunks_mut(CHUNK * naxis));
    for ((input, output), status) in coords.zip(status.chunks_mut(CHUNK)) {
        call(Chunk {
            rows: count(status.len())?,
            input: input.as_ptr(),
            output: output.as_mut_ptr(),
            status: status.as_mut_ptr().cast(),
        })?;
    }
    Ok(())
}

/// Turn a status of `lin.h` into a result.
fn check(function: &'static str, status: c_int, error: ShimError) -> Result<(), Error> {
    if status == 0 {
        return Ok(());
    }
    // SAFETY: the shim accepts any integer and returns a static text or null.
    let (kind, text) = unsafe {
        (
            ErrorKind::from_shim(native::wcsr_lin_kind(status)),
            ffi::status_text(native::wcsr_lin_text(status)),
        )
    };
    Err(error
        .into_library_error(function, kind, status, &text)
        .into())
}

mod native {
    use super::{ShimError, c_char, c_int, c_void};

    unsafe extern "C" {
        pub fn wcsr_lin_kind(status: c_int) -> c_int;
        pub fn wcsr_lin_text(status: c_int) -> *const c_char;
        pub fn wcsr_lin_new(
            naxis: c_int,
            crpix: *const f64,
            pc: *const f64,
            cdelt: *const f64,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_lin_copy(
            source: *const c_void,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_lin_free(lin: *mut c_void);
        #[cfg(wcslib_fixes)]
        pub fn wcsr_lin_attach(
            lin: *mut c_void,
            sequence: c_int,
            distortion: *const c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_lin_naxis(lin: *const c_void) -> c_int;
        pub fn wcsr_lin_crpix(lin: *const c_void) -> *const f64;
        pub fn wcsr_lin_pc(lin: *const c_void) -> *const f64;
        pub fn wcsr_lin_cdelt(lin: *const c_void) -> *const f64;
        pub fn wcsr_lin_is_affine(lin: *const c_void) -> c_int;
        pub fn wcsr_lin_distortion(lin: *const c_void, sequence: c_int) -> *const c_void;
        pub fn wcsr_lin_transform(
            lin: *const c_void,
            inverse: c_int,
            count: c_int,
            offset: f64,
            input: *const f64,
            output: *mut f64,
            row_status: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_lin_warp(
            lin: *const c_void,
            start: *const f64,
            end: *const f64,
            step: *const f64,
            samples: *mut c_int,
            max: *mut f64,
            mean: *mut f64,
            rms: *mut f64,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_lin_print(lin: *const c_void);
    }
}
