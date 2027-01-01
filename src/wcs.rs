//! A WCS that is ready to transform coordinates. Wraps `wcsp2s` and `wcss2p`
//! of `wcs.h`.

use std::ffi::{c_int, c_void};
use std::fmt;
use std::ops::Deref;

use crate::error::{CoordinateError, Error};
use crate::ffi::{self, ShimError};
use crate::params::{WcsParams, slice};

/// Values in the scratch arrays of one call into WCSLIB, for small, medium
/// and large input. The smallest holds a row of the largest possible WCS.
const SCRATCH: [usize; 3] = [64, 512, 2048];

/// Coordinates of the center of the first image pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PixelOrigin {
    /// The first pixel center is `[0.0, 0.0]`.
    ZeroBased,
    /// The first pixel center is `[1.0, 1.0]`.
    FitsOneBased,
}

impl PixelOrigin {
    /// Value to add to a pixel coordinate to get the FITS pixel coordinate.
    pub(crate) fn offset(self) -> f64 {
        match self {
            Self::ZeroBased => 1.0,
            Self::FitsOneBased => 0.0,
        }
    }
}

/// Transformed coordinates with a status per row.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Coordinates {
    /// `naxis` values per row, in row-major order. Invalid rows hold NaN.
    pub coords: Vec<f64>,
    /// Zero for a valid row. Otherwise a bit mask of the axes that WCSLIB
    /// rejected, bit `i` for FITS axis `i + 1` of the input.
    ///
    /// Zero does not guarantee finite values. [`Self::rows`] checks that too.
    pub status: Vec<u32>,
}

impl Coordinates {
    /// Iterate over the rows, with an error for each invalid one.
    pub fn rows(&self) -> impl Iterator<Item = Result<&[f64], CoordinateError>> {
        rows(&self.coords, &self.status)
    }
}

/// Transformed coordinates with WCSLIB's intermediate results.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CoordinateSteps {
    /// As [`Coordinates::coords`].
    pub coords: Vec<f64>,
    /// Intermediate world coordinates, `naxis` values per row. For celestial
    /// axes these are the projection plane coordinates in degrees.
    pub intermediate: Vec<f64>,
    /// Native longitude in degrees per row, NaN without celestial axes.
    pub phi: Vec<f64>,
    /// Native latitude in degrees per row, NaN without celestial axes.
    pub theta: Vec<f64>,
    /// As [`Coordinates::status`].
    pub status: Vec<u32>,
}

impl CoordinateSteps {
    /// Iterate over the rows of `coords`, with an error for each invalid one.
    pub fn rows(&self) -> impl Iterator<Item = Result<&[f64], CoordinateError>> {
        rows(&self.coords, &self.status)
    }
}

fn rows<'a>(
    coords: &'a [f64],
    status: &'a [u32],
) -> impl Iterator<Item = Result<&'a [f64], CoordinateError>> {
    let naxis = coords.len().checked_div(status.len()).unwrap_or(0).max(1);
    coords
        .chunks_exact(naxis)
        .zip(status)
        .map(|(row, &status)| check_row(row, status).map(|()| row))
}

fn check_row(row: &[f64], status: u32) -> Result<(), CoordinateError> {
    match status {
        0 if row.iter().all(|value| value.is_finite()) => Ok(()),
        0 => Err(CoordinateError::NonFiniteOutput),
        _ => Err(CoordinateError::InvalidCoordinate {
            fits_axis_mask: status,
        }),
    }
}

/// Caller-owned output of a transform with WCSLIB's intermediate results.
///
/// The fields have the meaning and length of those in [`CoordinateSteps`].
#[derive(Debug)]
#[allow(missing_docs)]
pub struct CoordinateStepsMut<'a> {
    pub coords: &'a mut [f64],
    pub intermediate: &'a mut [f64],
    pub phi: &'a mut [f64],
    pub theta: &'a mut [f64],
    pub status: &'a mut [u32],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Direction {
    PixelToWorld,
    WorldToPixel,
}

/// A coordinate transformation that is set up. Wraps a `struct wcsprm` after
/// `wcsset`.
///
/// Read keyword values through [`WcsParams`], to which this type
/// dereferences. They are WCSLIB's normalized values, not those of the header:
///
/// - `cunit` is in degrees for celestial and in SI units for spectral axes,
///   with `crval`, `cdelt` and `cd` scaled to match.
/// - `pc` is the matrix in use. For a `CD` matrix it is that matrix, and
///   `cdelt` is 1. For `CROTA` it is the rotation.
/// - `ctype` of the TPV, TPU, TNX and ZPX conventions names the plain
///   projection, and the `PV` cards of TPV and TPU have become a distortion.
/// - `lonpole`, `latpole`, `radesys` and `equinox` have their default values
///   filled in where they apply.
///
/// To change a value, go back with [`Wcs::into_params`] or
/// [`Wcs::to_params`] and call [`WcsParams::set`] again.
///
/// A value can move to another thread, but not be shared by threads, because
/// WCSLIB writes to its internals when it transforms. Give each thread a
/// [`Clone`].
///
/// Depending on the linked WCSLIB, `TSC`, `CSC`, `QSC` and `HPX` coordinates
/// are transformed one at a time.
///
/// ```
/// use wcslib_rust::{PixelOrigin, Wcs};
///
/// # fn main() -> Result<(), wcslib_rust::Error> {
/// let cards = [
///     "CTYPE1  = 'RA---TAN'",
///     "CTYPE2  = 'DEC--TAN'",
///     "CTYPE3  = 'FREQ'",
///     "CUNIT3  = 'GHz'",
///     "CRVAL3  = 1.4",
///     "CDELT3  = 0.001",
/// ]
/// .map(|text| {
///     let mut card = [b' '; 80];
///     card[..text.len()].copy_from_slice(text.as_bytes());
///     card
/// });
/// let wcs = Wcs::from_fits_cards(&cards)?;
/// assert_eq!(wcs.naxis(), 3);
/// assert_eq!(wcs.spectral_axis(), Some(2));
/// assert_eq!(wcs.cunit(), ["deg", "deg", "Hz"]);
///
/// let world = wcs.pixel_to_world(&[0.0, 0.0, 2.0], PixelOrigin::FitsOneBased)?;
/// assert_eq!(world.status, [0]);
/// assert!((world.coords[2] - 1.402e9).abs() < 1e-3);
/// # Ok(())
/// # }
/// ```
#[doc(alias = "wcsprm")]
pub struct Wcs {
    params: WcsParams,
    /// Give WCSLIB one point per call.
    #[cfg(not(wcslib_fixes))]
    single_points: bool,
}

impl Clone for Wcs {
    /// Deep copy, see [`Wcs::try_clone`].
    ///
    /// # Panics
    ///
    /// Panics if WCSLIB cannot allocate the copy, the only reason to fail.
    fn clone(&self) -> Self {
        self.try_clone()
            .unwrap_or_else(|error| panic!("could not copy the WCS: {error}"))
    }
}

impl Deref for Wcs {
    type Target = WcsParams;

    fn deref(&self) -> &WcsParams {
        &self.params
    }
}

impl Wcs {
    /// Wrap parameters after a successful `wcsset` in bypass mode.
    pub(crate) fn from_set_params(params: WcsParams) -> Self {
        Self {
            #[cfg(not(wcslib_fixes))]
            single_points: params
                .ctype()
                .iter()
                .any(|ctype| matches!(ctype.get(4..8), Some("-TSC" | "-CSC" | "-QSC" | "-HPX"))),
            params,
        }
    }

    /// Take ownership of a struct allocated by the shim and set up in bypass
    /// mode (`wcsr_set` in `shim/wcs.c`).
    ///
    /// # Safety
    ///
    /// As for [`WcsParams::from_ptr`], after a successful `wcsr_set`.
    #[allow(dead_code, reason = "for modules whose shim returns a new struct")]
    pub(crate) unsafe fn from_set_ptr(native: std::ptr::NonNull<c_void>) -> Self {
        // SAFETY: guaranteed by the caller.
        Self::from_set_params(unsafe { WcsParams::from_ptr(native) })
    }

    /// The `struct wcsprm` for WCSLIB calls that keep it set up and change
    /// neither keyword values nor derived values.
    ///
    /// Such calls can write `err` and scratch members. This is sound behind
    /// `&self` because the type is not `Sync` and no Rust reference points to
    /// those members.
    pub(crate) fn as_call_ptr(&self) -> *mut c_void {
        self.params.as_ptr().cast_mut()
    }

    /// Give up the setup to change keyword values.
    ///
    /// The values are the normalized ones, see [`Wcs`].
    pub fn into_params(self) -> WcsParams {
        // A second setup of the same struct does not release the matrices of
        // the first, but freeing the struct does.
        #[cfg(not(wcslib_fixes))]
        let mut params = self.params.clone();
        #[cfg(wcslib_fixes)]
        let mut params = self.params;
        params.unset();
        params
    }

    /// Copy the keyword values to change them. Wraps `wcssub`.
    ///
    /// The values are the normalized ones, see [`Wcs`].
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate the copy.
    pub fn to_params(&self) -> Result<WcsParams, Error> {
        self.params.try_clone()
    }

    /// Copy this WCS, ready for use. Wraps `wcssub` and `wcsset`.
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate the copy.
    #[doc(alias = "wcscopy")]
    pub fn try_clone(&self) -> Result<Self, Error> {
        let mut copy = self.to_params()?.set()?;
        copy.set_bounds_checks(self.bounds_checks());
        Ok(copy)
    }

    fn axis(&self, get: unsafe extern "C" fn(*const c_void) -> c_int) -> Option<usize> {
        // SAFETY: self owns a struct that is set up, and get reads it.
        usize::try_from(unsafe { get(self.as_ptr()) }).ok()
    }

    /// Zero-based index of the celestial longitude axis.
    #[doc(alias = "lng")]
    pub fn longitude_axis(&self) -> Option<usize> {
        self.axis(native::wcsr_get_lng)
    }

    /// Zero-based index of the celestial latitude axis.
    #[doc(alias = "lat")]
    pub fn latitude_axis(&self) -> Option<usize> {
        self.axis(native::wcsr_get_lat)
    }

    /// Zero-based index of the spectral axis.
    #[doc(alias = "spec")]
    pub fn spectral_axis(&self) -> Option<usize> {
        self.axis(native::wcsr_get_spec)
    }

    /// Zero-based index of the time axis.
    #[doc(alias = "time")]
    pub fn time_axis(&self) -> Option<usize> {
        self.axis(native::wcsr_get_time)
    }

    /// Zero-based index of the `CUBEFACE` axis of a quad-cube projection.
    #[doc(alias = "cubeface")]
    pub fn cubeface_axis(&self) -> Option<usize> {
        self.axis(native::wcsr_get_cubeface)
    }

    /// WCSLIB's four-digit type code of each axis.
    ///
    /// The thousands digit is the kind of coordinate (0 other, 1 Stokes or
    /// cube face, 2 celestial, 3 spectral, 4 time), the hundreds digit the
    /// algorithm (0 linear, 1 quantized, 2 celestial projection, 3 spectral,
    /// 4 logarithmic, 5 tabular). The last two digits depend on the kind.
    /// See `wcsprm::types` in `wcs.h`.
    #[doc(alias = "types")]
    pub fn axis_types(&self) -> &[i32] {
        // SAFETY: wcsset allocates naxis values, unchanged while self is
        // borrowed.
        unsafe { slice(native::wcsr_get_types(self.as_ptr()), self.naxis()) }
    }

    /// Transform pixel to world coordinates. Wraps `wcsp2s`.
    ///
    /// `pixels` holds `naxis` values per row in FITS axis order. The world
    /// coordinates have the same shape and the units of
    /// [`cunit`](WcsParams::cunit).
    ///
    /// WCSLIB never sees a row with NaN or infinity. Its status flags those
    /// input values.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for an incomplete row and
    /// [`Error::Library`] if WCSLIB fails the whole batch. Invalid
    /// coordinates are reported in [`Coordinates::status`].
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world(
        &self,
        pixels: &[f64],
        origin: PixelOrigin,
    ) -> Result<Coordinates, Error> {
        self.allocate(pixels, origin, Direction::PixelToWorld)
    }

    /// Transform world to pixel coordinates. Wraps `wcss2p`.
    ///
    /// `world` holds `naxis` values per row in FITS axis order, in the units
    /// of [`cunit`](WcsParams::cunit). Otherwise as [`Self::pixel_to_world`].
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel(&self, world: &[f64], origin: PixelOrigin) -> Result<Coordinates, Error> {
        self.allocate(world, origin, Direction::WorldToPixel)
    }

    /// Transform one pixel to world coordinates. Wraps `wcsp2s`.
    ///
    /// The array has one value per axis, in FITS axis order, with the units
    /// of [`cunit`](WcsParams::cunit). Prefer [`Self::pixel_to_world`] for many
    /// pixels.
    ///
    /// ```
    /// use wcslib_rust::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let cube = Wcs::builder(3)
    ///     .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
    ///     .crval([83.0, 22.0, 1.4e9])
    ///     .cdelt([-0.01, 0.01, 1e6])
    ///     .build()?;
    /// let [_ra, _dec, freq] =
    ///     cube.pixel_to_world_one([9.0, 9.0, 2.0], PixelOrigin::FitsOneBased)?;
    /// assert_eq!(freq, 1.402e9);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the array does not have
    /// [`naxis`](WcsParams::naxis) elements, [`Error::Coordinate`] if the
    /// pixel is invalid and [`Error::Library`] if WCSLIB fails otherwise.
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_one<const N: usize>(
        &self,
        pixel: [f64; N],
        origin: PixelOrigin,
    ) -> Result<[f64; N], Error> {
        self.transform_one(pixel, origin, Direction::PixelToWorld)
    }

    /// Transform one world coordinate to a pixel. Wraps `wcss2p`.
    ///
    /// The inverse of [`Self::pixel_to_world_one`]. Prefer
    /// [`Self::world_to_pixel`] for many coordinates.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_one`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_one<const N: usize>(
        &self,
        world: [f64; N],
        origin: PixelOrigin,
    ) -> Result<[f64; N], Error> {
        self.transform_one(world, origin, Direction::WorldToPixel)
    }

    fn transform_one<const N: usize>(
        &self,
        input: [f64; N],
        origin: PixelOrigin,
        direction: Direction,
    ) -> Result<[f64; N], Error> {
        if N != self.naxis() {
            return Err(Error::InvalidArgument(
                "the coordinate does not have one value per axis",
            ));
        }
        let (mut output, mut status) = ([0.0; N], [0]);
        self.transform(&input, origin, direction, &mut output, &mut status, None)?;
        check_row(&output, status[0])?;
        Ok(output)
    }

    /// As [`Self::pixel_to_world`], writing into slices of the caller.
    ///
    /// `world` has the length of `pixels`, `status` one element per row.
    /// Their contents are unspecified after an error.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world`], and [`Error::InvalidArgument`] if an
    /// output slice has the wrong length.
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_into(
        &self,
        pixels: &[f64],
        origin: PixelOrigin,
        world: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(pixels, origin, Direction::PixelToWorld, world, status, None)
    }

    /// As [`Self::world_to_pixel`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_into`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_into(
        &self,
        world: &[f64],
        origin: PixelOrigin,
        pixels: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(world, origin, Direction::WorldToPixel, pixels, status, None)
    }

    /// As [`Self::pixel_to_world`], with WCSLIB's intermediate results.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world`].
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_steps(
        &self,
        pixels: &[f64],
        origin: PixelOrigin,
    ) -> Result<CoordinateSteps, Error> {
        self.allocate_steps(pixels, origin, Direction::PixelToWorld)
    }

    /// As [`Self::world_to_pixel`], with WCSLIB's intermediate results.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_steps(
        &self,
        world: &[f64],
        origin: PixelOrigin,
    ) -> Result<CoordinateSteps, Error> {
        self.allocate_steps(world, origin, Direction::WorldToPixel)
    }

    /// As [`Self::pixel_to_world_steps`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_into`].
    #[doc(alias = "wcsp2s")]
    pub fn pixel_to_world_steps_into(
        &self,
        pixels: &[f64],
        origin: PixelOrigin,
        output: CoordinateStepsMut<'_>,
    ) -> Result<(), Error> {
        self.transform_steps(pixels, origin, Direction::PixelToWorld, output)
    }

    /// As [`Self::world_to_pixel_steps`], writing into slices of the caller.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_to_world_into`].
    #[doc(alias = "wcss2p")]
    pub fn world_to_pixel_steps_into(
        &self,
        world: &[f64],
        origin: PixelOrigin,
        output: CoordinateStepsMut<'_>,
    ) -> Result<(), Error> {
        self.transform_steps(world, origin, Direction::WorldToPixel, output)
    }

    fn allocate(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
    ) -> Result<Coordinates, Error> {
        let mut output = Coordinates {
            coords: vec![0.0; input.len()],
            status: vec![0; input.len() / self.naxis()],
        };
        let Coordinates { coords, status } = &mut output;
        self.transform(input, origin, direction, coords, status, None)?;
        Ok(output)
    }

    fn allocate_steps(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
    ) -> Result<CoordinateSteps, Error> {
        let rows = input.len() / self.naxis();
        let mut output = CoordinateSteps {
            coords: vec![0.0; input.len()],
            intermediate: vec![0.0; input.len()],
            phi: vec![0.0; rows],
            theta: vec![0.0; rows],
            status: vec![0; rows],
        };
        let slices = CoordinateStepsMut {
            coords: &mut output.coords,
            intermediate: &mut output.intermediate,
            phi: &mut output.phi,
            theta: &mut output.theta,
            status: &mut output.status,
        };
        self.transform_steps(input, origin, direction, slices)?;
        Ok(output)
    }

    fn transform_steps(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
        output: CoordinateStepsMut<'_>,
    ) -> Result<(), Error> {
        let steps = Steps {
            intermediate: output.intermediate,
            phi: output.phi,
            theta: output.theta,
        };
        self.transform(
            input,
            origin,
            direction,
            output.coords,
            output.status,
            Some(steps),
        )
    }

    fn transform(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
        output: &mut [f64],
        status: &mut [u32],
        steps: Option<Steps<'_>>,
    ) -> Result<(), Error> {
        let naxis = self.naxis();
        let rows = input.len() / naxis;
        if !input.len().is_multiple_of(naxis) {
            return Err(Error::InvalidArgument(
                "the input is not a whole number of coordinate rows",
            ));
        }
        let steps_match = steps.as_ref().is_none_or(|steps| {
            steps.intermediate.len() == input.len()
                && steps.phi.len() == rows
                && steps.theta.len() == rows
        });
        if output.len() != input.len() || status.len() != rows || !steps_match {
            return Err(Error::InvalidArgument(
                "an output slice does not match the length of the input",
            ));
        }
        let batch = Batch {
            input,
            offset: origin.offset(),
            direction,
            output,
            status,
            steps,
        };
        if input.len() <= SCRATCH[0] {
            self.transform_chunks::<{ SCRATCH[0] }>(batch)
        } else if input.len() <= SCRATCH[1] {
            self.transform_chunks::<{ SCRATCH[1] }>(batch)
        } else {
            self.transform_chunks::<{ SCRATCH[2] }>(batch)
        }
    }

    // Keep the large stack frame separate from calls using the small buffer.
    #[inline(never)]
    fn transform_chunks<const SIZE: usize>(&self, batch: Batch<'_>) -> Result<(), Error> {
        let naxis = self.naxis();
        let inverse = batch.direction == Direction::WorldToPixel;
        let mut finite = [0.0; SIZE];
        let mut intermediate = [0.0; SIZE];
        let mut phi = [0.0; SIZE];
        let mut theta = [0.0; SIZE];
        let mut steps = batch.steps;
        let chunk_rows = SIZE / naxis;

        for (chunk, input) in batch.input.chunks(chunk_rows * naxis).enumerate() {
            let rows = input.len() / naxis;
            let first = chunk * chunk_rows;
            let values = first * naxis..(first + rows) * naxis;
            let output = &mut batch.output[values.clone()];
            let status = &mut batch.status[first..first + rows];
            let (intermediate, phi, theta) = match &mut steps {
                Some(steps) => (
                    &mut steps.intermediate[values],
                    &mut steps.phi[first..first + rows],
                    &mut steps.theta[first..first + rows],
                ),
                None => (
                    &mut intermediate[..input.len()],
                    &mut phi[..rows],
                    &mut theta[..rows],
                ),
            };
            // WCSLIB leaves these alone without celestial axes.
            phi.fill(f64::NAN);
            theta.fill(f64::NAN);

            // Pack the finite rows at the front.
            let mut count = 0;
            for row in input.chunks_exact(naxis) {
                if row.iter().all(|value| value.is_finite()) {
                    let target = &mut finite[count * naxis..(count + 1) * naxis];
                    let shift = if inverse { 0.0 } else { batch.offset };
                    for (target, value) in target.iter_mut().zip(row) {
                        *target = value + shift;
                    }
                    count += 1;
                }
            }
            if count > 0 {
                self.call(
                    batch.direction,
                    &finite[..count * naxis],
                    &mut output[..count * naxis],
                    &mut intermediate[..count * naxis],
                    &mut phi[..count],
                    &mut theta[..count],
                    &mut status[..count],
                )?;
            }

            // Move the results to their rows, from the last to the first.
            for (row, values) in input.chunks_exact(naxis).enumerate().rev() {
                let mut invalid = 0;
                for (axis, value) in values.iter().enumerate() {
                    if !value.is_finite() {
                        invalid |= 1 << axis;
                    }
                }
                if invalid == 0 {
                    count -= 1;
                    invalid = status[count];
                    if count != row {
                        let source = count * naxis..(count + 1) * naxis;
                        output.copy_within(source.clone(), row * naxis);
                        intermediate.copy_within(source, row * naxis);
                        phi[row] = phi[count];
                        theta[row] = theta[count];
                    }
                }
                let target = row * naxis..(row + 1) * naxis;
                status[row] = invalid;
                if invalid != 0 {
                    // WCSLIB does not define the values of a flagged row.
                    output[target.clone()].fill(f64::NAN);
                    intermediate[target].fill(f64::NAN);
                    phi[row] = f64::NAN;
                    theta[row] = f64::NAN;
                } else if inverse && batch.offset != 0.0 {
                    for value in &mut output[target] {
                        *value -= batch.offset;
                    }
                }
            }
        }
        Ok(())
    }

    /// Transform with `wcsp2s` or `wcss2p`, with FITS pixel coordinates. The
    /// values of rows with a nonzero status are undefined.
    #[allow(clippy::too_many_arguments, reason = "mirrors the WCSLIB function")]
    pub(crate) fn call(
        &self,
        direction: Direction,
        input: &[f64],
        output: &mut [f64],
        intermediate: &mut [f64],
        phi: &mut [f64],
        theta: &mut [f64],
        status: &mut [u32],
    ) -> Result<(), Error> {
        let rows = status.len();
        let values = rows * self.naxis();
        assert!(
            rows > 0
                && [input.len(), output.len(), intermediate.len()] == [values; 3]
                && [phi.len(), theta.len()] == [rows; 2],
            "array lengths of a WCSLIB transform"
        );
        #[cfg(not(wcslib_fixes))]
        if self.single_points && rows > 1 {
            let naxis = self.naxis();
            for row in 0..rows {
                let values = row * naxis..(row + 1) * naxis;
                self.call(
                    direction,
                    &input[values.clone()],
                    &mut output[values.clone()],
                    &mut intermediate[values],
                    &mut phi[row..=row],
                    &mut theta[row..=row],
                    &mut status[row..=row],
                )?;
            }
            return Ok(());
        }
        let count = c_int::try_from(rows)
            .map_err(|_| Error::InvalidArgument("too many coordinates for one call"))?;
        let inverse = direction == Direction::WorldToPixel;
        let mut error = ShimError::new();
        // SAFETY: the struct is set up, used by this thread alone and not
        // changed beyond err. The lengths are checked above. u32 and c_int
        // have the same layout.
        let result = unsafe {
            native::wcsr_transform(
                self.as_call_ptr(),
                c_int::from(inverse),
                count,
                input.as_ptr(),
                output.as_mut_ptr(),
                intermediate.as_mut_ptr(),
                phi.as_mut_ptr(),
                theta.as_mut_ptr(),
                status.as_mut_ptr().cast(),
                &mut error,
            )
        };
        if result != 0 {
            let function = if inverse { "wcss2p" } else { "wcsp2s" };
            return Err(ffi::wcs_error(function, result, error));
        }
        Ok(())
    }
}

struct Steps<'a> {
    intermediate: &'a mut [f64],
    phi: &'a mut [f64],
    theta: &'a mut [f64],
}

struct Batch<'a> {
    input: &'a [f64],
    offset: f64,
    direction: Direction,
    output: &'a mut [f64],
    status: &'a mut [u32],
    steps: Option<Steps<'a>>,
}

impl fmt::Debug for Wcs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Wcs").field(&self.params).finish()
    }
}

impl fmt::Display for Wcs {
    /// One line per axis with its type, unit, reference pixel, reference
    /// value and scale, and a last line `with distortion` if there is one.
    ///
    /// The scale is the increment `CDELT`, followed by the row of the matrix
    /// `PC` unless it is the unit matrix, or the row of the matrix `CD`. All
    /// values are the normalized ones, see [`Wcs`].
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let naxis = self.naxis();
        let quote = |texts: Vec<&str>| texts.iter().map(|text| format!("'{text}'")).collect();
        let show = |values: &[f64]| values.iter().map(|value| format!("{value:?}")).collect();
        let mut columns: Vec<(&str, Vec<String>)> = vec![
            ("Axis", (1..=naxis).map(|axis| format!("{axis}:")).collect()),
            (" CTYPE", quote(self.ctype())),
            (" CUNIT", quote(self.cunit())),
            (" CRPIX", show(self.crpix())),
            (" CRVAL", show(self.crval())),
        ];
        let matrix = match self.cd() {
            Some(cd) => Some((" CD", cd)),
            None => {
                columns.push((" CDELT", show(self.cdelt())));
                let is_unit = |(index, &value): (usize, &f64)| {
                    value == f64::from(u8::from(index % (naxis + 1) == 0))
                };
                let pc = self.pc();
                (!pc.iter().enumerate().all(is_unit)).then_some((" PC", pc))
            }
        };
        if let Some((name, matrix)) = matrix {
            for column in 0..naxis {
                let values: Vec<f64> = matrix.iter().skip(column).step_by(naxis).copied().collect();
                columns.push((if column == 0 { name } else { "" }, show(&values)));
            }
        }
        for axis in 0..naxis {
            if axis > 0 {
                f.write_str("\n")?;
            }
            for (position, (name, values)) in columns.iter().enumerate() {
                let value = &values[axis];
                // No blanks at the end of the line.
                let width = if position + 1 == columns.len() {
                    0
                } else {
                    values.iter().map(String::len).max().unwrap_or(0)
                };
                write!(f, "{name} {value:width$}")?;
            }
        }
        if self.has_distortion() {
            f.write_str("\nwith distortion")?;
        }
        Ok(())
    }
}

mod native {
    use std::ffi::{c_double, c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_get_lng(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_lat(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_spec(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_time(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_cubeface(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_types(wcs: *const c_void) -> *const c_int;
        pub fn wcsr_transform(
            wcs: *mut c_void,
            inverse: c_int,
            count: c_int,
            input: *const c_double,
            output: *mut c_double,
            intermediate: *mut c_double,
            phi: *mut c_double,
            theta: *mut c_double,
            row_status: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
    }
}
