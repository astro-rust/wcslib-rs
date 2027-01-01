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
//! use wcslib_rust::linear::Linear;
//! use wcslib_rust::PixelOrigin;
//!
//! // Two axes, rotated by 90 degrees, with 0.5 units per pixel.
//! let linear = Linear::new(&[10.0, 20.0], &[0.0, -1.0, 1.0, 0.0], &[0.5, 0.5])?;
//!
//! let world = linear.pixel_to_intermediate(&[11.0, 22.0], PixelOrigin::OneBased)?;
//! assert_eq!(world.values(), [-1.0, 0.5]);
//!
//! let pixel = linear.intermediate_to_pixel(world.values(), PixelOrigin::OneBased)?;
//! assert_eq!(pixel.values(), [11.0, 22.0]);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! The intermediate world coordinates of a `Wcs` are also available from
//! [`Wcs::pixel_to_world_steps`]. [`Wcs::to_linear`] extracts the linear part.
//!
//! # Not included
//!
//! `linini` and `lindis` use limits that are set for the whole process, `lininit`
//! and `lindist` get them as an argument. `linsize` and `linenq` report internal
//! state of the C struct. `linperr` prints what [`Error`] shows. `matinv` inverts
//! any matrix, [`Linear::inverse_matrix`] has the one in use.

use std::ffi::{c_int, c_void};
use std::fmt;
use std::marker::PhantomData;
use std::ptr::NonNull;

use crate::coordinates::{Coordinates, PixelOrigin, Status};
use crate::distortion::{
    Distortion, DistortionParams, DistortionStatistics, Domain, RawStatistics, Stage, sample,
};
use crate::error::Error;
use crate::ffi::{self, ShimError, status_codes};
use crate::params::slice;
use crate::wcs::Wcs;

status_codes!(CODES, wcsr_lin_kind, wcsr_lin_text);

/// Rows in one call into the shim.
const CHUNK: usize = 1024;

/// A linear transformation with optional distortions. Wraps a
/// `struct linprm` after `linset`.
///
/// As for [`Wcs`], a value can move to another thread but not be shared. Give
/// each thread a clone.
#[doc(alias = "linprm")]
#[doc(alias = "linfree")]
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
    /// more axes than WCSLIB supports. A matrix is singular if its rows are
    /// linearly dependent within rounding error.
    #[doc(alias = "lininit")]
    #[doc(alias = "linset")]
    pub fn new(crpix: &[f64], pc: &[f64], cdelt: &[f64]) -> Result<Self, Error> {
        ffi::init()?;
        let naxis = crpix.len();
        if naxis == 0 || cdelt.len() != naxis || naxis.checked_mul(naxis) != Some(pc.len()) {
            return Err(Error::invalid(
                "crpix, pc, cdelt",
                "have lengths that do not match",
            ));
        }
        if ![crpix, pc, cdelt]
            .into_iter()
            .flatten()
            .all(|value| value.is_finite())
        {
            return Err(Error::invalid("crpix, pc, cdelt", "need finite values"));
        }
        let count = count(naxis)?;
        // SAFETY: the slices have the naxis or naxis * naxis values that the
        // shim copies.
        let native = CODES.construct("linset", |output, error| unsafe {
            native::wcsr_lin_new(
                count,
                crpix.as_ptr(),
                pc.as_ptr(),
                cdelt.as_ptr(),
                output,
                error,
            )
        })?;
        Ok(Self { native })
    }

    /// Insert `distortion` at its stage, in place of any other. Wraps
    /// `lindist`.
    ///
    /// ```
    /// use wcslib_rust::distortion::*;
    /// use wcslib_rust::linear::Linear;
    /// use wcslib_rust::PixelOrigin;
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
    /// let world = linear.pixel_to_intermediate(&[5.0, 10.0], PixelOrigin::OneBased)?;
    /// assert_eq!(world.values(), [10.0, 20.2]);
    /// # Ok::<(), wcslib_rust::Error>(())
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the numbers of axes differ, and
    /// [`Error::Library`] if WCSLIB cannot set up the result.
    #[doc(alias = "lindist")]
    #[expect(
        clippy::needless_pass_by_value,
        reason = "the distortion becomes a part of the transformation"
    )]
    pub fn with_distortion(self, distortion: Distortion) -> Result<Self, Error> {
        if distortion.naxis() != self.naxis() {
            return Err(Error::invalid(
                "distortion",
                "has a different number of axes",
            ));
        }
        // SAFETY: both structs are valid and self is owned. The shim copies
        // the distortion, so each value frees its own memory.
        CODES.call("lindist", |error| unsafe {
            native::wcsr_lin_attach(
                self.native.as_ptr(),
                distortion.stage().sequence(),
                distortion.as_ptr(),
                error,
            )
        })?;
        Ok(self)
    }

    /// Number of axes.
    #[must_use]
    pub fn naxis(&self) -> usize {
        self.as_ref().naxis()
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

    /// The matrix from pixel offsets to intermediate world coordinates in
    /// row-major order: the product of `CDELTi` and `PCi_j`.
    ///
    /// With a distortion that follows the matrix, WCSLIB applies `CDELTi`
    /// after the distortion and this is `PCi_j` alone.
    #[doc(alias = "piximg")]
    #[must_use]
    pub fn matrix(&self) -> Vec<f64> {
        // SAFETY: self owns a struct that is set up. The matrix is null or
        // holds naxis * naxis values, unchanged while self is borrowed.
        let matrix = unsafe { native::wcsr_lin_piximg(self.native.as_ptr()) };
        self.stored_or_diagonal(matrix, |scale| scale)
    }

    /// The inverse of [`Self::matrix`].
    #[doc(alias = "imgpix")]
    #[must_use]
    pub fn inverse_matrix(&self) -> Vec<f64> {
        // SAFETY: as in matrix.
        let matrix = unsafe { native::wcsr_lin_imgpix(self.native.as_ptr()) };
        self.stored_or_diagonal(matrix, f64::recip)
    }

    /// Copy a matrix. WCSLIB stores none if `PCi_j` is the unit matrix.
    fn stored_or_diagonal(&self, matrix: *const f64, element: impl Fn(f64) -> f64) -> Vec<f64> {
        let naxis = self.naxis();
        if !self.is_unity() {
            // SAFETY: the callers pass null or naxis * naxis values.
            return unsafe { slice(matrix, naxis * naxis) }.to_vec();
        }
        let is_sequent = self.sequent_distortion().is_some();
        let mut diagonal = vec![0.0; naxis * naxis];
        for (axis, &cdelt) in self.cdelt().iter().enumerate() {
            diagonal[axis * (naxis + 1)] = if is_sequent { 1.0 } else { element(cdelt) };
        }
        diagonal
    }

    /// Whether the matrix [`pc`](Self::pc) is the unit matrix.
    #[doc(alias = "unity")]
    #[must_use]
    pub fn is_unity(&self) -> bool {
        // SAFETY: self owns an initialized struct.
        unsafe { native::wcsr_lin_is_unity(self.native.as_ptr()) != 0 }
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
        self.as_ref().distortion(Stage::Prior)
    }

    /// The distortion after the matrix, or `None`.
    #[doc(alias = "disseq")]
    #[must_use]
    pub fn sequent_distortion(&self) -> Option<DistortionParams> {
        self.as_ref().distortion(Stage::Sequent)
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
        intermediate: &[f64],
        origin: PixelOrigin,
    ) -> Result<Coordinates, Error> {
        allocate(intermediate, self.naxis(), |output, status| {
            self.intermediate_to_pixel_into(intermediate, origin, output, status)
        })
    }

    /// As [`Self::pixel_to_intermediate`], writing into slices of the caller.
    ///
    /// `intermediate` has the length of `pixels`, `status` one element per row.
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
        intermediate: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(pixels, origin, intermediate, status, false)
    }

    /// As [`Self::intermediate_to_pixel`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_intermediate_into`].
    #[doc(alias = "linx2p")]
    pub fn intermediate_to_pixel_into(
        &self,
        intermediate: &[f64],
        origin: PixelOrigin,
        pixels: &mut [f64],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(intermediate, origin, pixels, status, true)
    }

    fn transform(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        output: &mut [f64],
        status: &mut [Status],
        inverse: bool,
    ) -> Result<(), Error> {
        let name = if inverse { "linx2p" } else { "linp2x" };
        for_chunks(input, output, status, self.naxis(), |chunk| {
            // SAFETY: the pointers are to chunk.rows rows. The value is not
            // Sync, so no other call uses the struct.
            CODES.call(name, |error| unsafe {
                native::wcsr_lin_transform(
                    self.native.as_ptr(),
                    c_int::from(inverse),
                    chunk.rows,
                    origin.offset(),
                    chunk.input,
                    chunk.output,
                    chunk.status,
                    error,
                )
            })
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
    ) -> Result<DistortionStatistics, Error> {
        self.as_ref().distortion_statistics(domain, origin)
    }

    /// Copy the transformation. Wraps `lincpy` and `linset`.
    ///
    /// [`Clone`] does the same and panics if there is no memory for the copy.
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate or set up the copy.
    #[doc(alias = "lincpy")]
    pub fn try_clone(&self) -> Result<Self, Error> {
        self.as_ref().to_linear()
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
        let ((), text) = ffi::describe(|| unsafe { native::wcsr_lin_print(self.native.as_ptr()) })?;
        Ok(text)
    }

    fn as_ref(&self) -> LinearRef<'_> {
        // SAFETY: self owns a struct that is set up. The result borrows self,
        // which is not Sync.
        unsafe { LinearRef::new(self.native.as_ptr()) }
    }
}

impl Clone for Linear {
    /// Deep copy, see [`Linear::try_clone`].
    ///
    /// # Panics
    ///
    /// Panics if WCSLIB cannot allocate the copy.
    fn clone(&self) -> Self {
        self.try_clone()
            .unwrap_or_else(|error| panic!("could not copy the linear transformation: {error}"))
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
        self.linear_ref().to_linear()
    }
}

/// A borrowed `struct linprm` that is set up: that of a [`Linear`], or the one
/// inside a [`Wcs`].
#[derive(Clone, Copy)]
pub(crate) struct LinearRef<'a> {
    native: *mut c_void,
    owner: PhantomData<&'a ()>,
}

impl LinearRef<'_> {
    /// # Safety
    ///
    /// `native` must point to a `struct linprm` that is set up and, for the
    /// lifetime of the result, neither freed nor used by another thread.
    pub(crate) unsafe fn new(native: *mut c_void) -> Self {
        Self {
            native,
            owner: PhantomData,
        }
    }

    fn naxis(self) -> usize {
        // SAFETY: the struct is valid, see new.
        usize::try_from(unsafe { native::wcsr_lin_naxis(self.native) }).unwrap_or_default()
    }

    /// The distortion at `stage`.
    pub(crate) fn distortion(self, stage: Stage) -> Option<DistortionParams> {
        // SAFETY: the struct is valid, see new. Its distortions are null or
        // initialized.
        unsafe {
            let distortion = native::wcsr_lin_distortion(self.native, stage.sequence());
            DistortionParams::read(distortion, stage)
        }
    }

    /// Size of the distortions. See [`Wcs::distortion_statistics`].
    pub(crate) fn distortion_statistics(
        self,
        domain: &[Domain],
        origin: PixelOrigin,
    ) -> Result<DistortionStatistics, Error> {
        let call = |start: &[f64], end: &[f64], step: &[f64], output: &mut RawStatistics| {
            // SAFETY: the struct is valid and used by this call alone, see new.
            // The input arrays have naxis and the output arrays naxis + 1
            // values.
            CODES.call("linwarp", |error| unsafe {
                native::wcsr_lin_warp(
                    self.native,
                    start.as_ptr(),
                    end.as_ptr(),
                    step.as_ptr(),
                    &mut output.samples,
                    output.max.as_mut_ptr(),
                    output.mean.as_mut_ptr(),
                    output.rms.as_mut_ptr(),
                    error,
                )
            })
        };
        sample(domain, self.naxis(), origin.offset(), call)
    }

    /// Copy the struct and set up the copy.
    fn to_linear(self) -> Result<Linear, Error> {
        // SAFETY: the struct is valid, see new.
        let native = CODES.construct("lincpy", |output, error| unsafe {
            native::wcsr_lin_copy(self.native, output, error)
        })?;
        Ok(Linear { native })
    }
}

/// Convert a number of elements for WCSLIB.
pub(crate) fn count(count: usize) -> Result<c_int, Error> {
    c_int::try_from(count).map_err(|_| Error::invalid("input", "has too many elements for WCSLIB"))
}

/// Allocate output for `input` and fill it with `fill`.
pub(crate) fn allocate(
    input: &[f64],
    naxis: usize,
    fill: impl FnOnce(&mut [f64], &mut [Status]) -> Result<(), Error>,
) -> Result<Coordinates, Error> {
    let mut output = Coordinates::new(input.len(), naxis);
    let (values, status) = output.slices();
    fill(values, status)?;
    Ok(output)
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
    status: &mut [Status],
    naxis: usize,
    mut call: impl FnMut(Chunk) -> Result<(), Error>,
) -> Result<(), Error> {
    if !input.len().is_multiple_of(naxis) {
        return Err(Error::INCOMPLETE_ROW);
    }
    if output.len() != input.len() || status.len() != input.len() / naxis {
        return Err(Error::OUTPUT_LENGTH);
    }
    let mut row_status = [0; CHUNK];
    let coords = input
        .chunks(CHUNK * naxis)
        .zip(output.chunks_mut(CHUNK * naxis));
    for ((input, output), status) in coords.zip(status.chunks_mut(CHUNK)) {
        call(Chunk {
            rows: count(status.len())?,
            input: input.as_ptr(),
            output: output.as_mut_ptr(),
            status: row_status.as_mut_ptr(),
        })?;
        let rows = input
            .chunks_exact(naxis)
            .zip(output.chunks_exact_mut(naxis));
        for (((input, output), status), &bits) in rows.zip(status).zip(&row_status) {
            *status = Status::of_row(input, bits.cast_unsigned(), output);
            if !status.is_valid() {
                output.fill(f64::NAN);
            }
        }
    }
    Ok(())
}

mod native {
    use super::{ShimError, c_int, c_void};

    unsafe extern "C" {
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
        pub fn wcsr_lin_piximg(lin: *const c_void) -> *const f64;
        pub fn wcsr_lin_imgpix(lin: *const c_void) -> *const f64;
        pub fn wcsr_lin_is_unity(lin: *const c_void) -> c_int;
        pub fn wcsr_lin_is_affine(lin: *const c_void) -> c_int;
        pub fn wcsr_lin_distortion(lin: *const c_void, sequence: c_int) -> *const c_void;
        pub fn wcsr_lin_transform(
            lin: *mut c_void,
            inverse: c_int,
            count: c_int,
            offset: f64,
            input: *const f64,
            output: *mut f64,
            row_status: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_lin_warp(
            lin: *mut c_void,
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
