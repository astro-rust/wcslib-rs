//! A WCS that is ready to transform coordinates. Wraps `wcsp2s` and `wcss2p`
//! of `wcs.h`.

use std::ffi::{c_int, c_void};
use std::fmt;
use std::ops::Deref;

use crate::coordinates::{CoordinateSteps, CoordinateStepsMut, Coordinates, PixelOrigin, Status};
use crate::error::Error;
use crate::ffi::{self, ShimError, WCS};
use crate::keywords::MatrixForm;
use crate::params::{WcsParams, slice};
use crate::projection::BoundsChecks;

/// Values in the scratch arrays of one call into WCSLIB, for a few rows, and
/// for small, medium and large input. The second one and those after it hold a
/// row of the largest possible WCS.
const SCRATCH: [usize; 4] = [8, 64, 512, 2048];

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
///   with `crval`, `cdelt` and `cd` scaled to match. A `-TAB` axis keeps the
///   units of the table.
/// - `pc` is the matrix in use. For a `CD` matrix it is that matrix, and
///   `cdelt` is 1. For `CROTA` it is the rotation.
/// - `ctype` of the TPV, TPU, TNX and ZPX conventions names the plain
///   projection, and the `PV` cards of TPV and TPU have become a distortion.
/// - `lonpole`, `latpole`, `radesys` and `equinox` have their default values
///   filled in where they apply.
///
/// To change a value, go back with [`Wcs::into_params`] or
/// [`Wcs::to_params`] and call [`WcsParams::into_wcs`] again.
///
/// A value can move to another thread, but not be shared by threads, because
/// WCSLIB writes to its internals when it transforms. Give each thread a
/// [`Clone`].
///
/// ```
/// use wcslib::{PixelOrigin, Wcs, header};
///
/// # fn main() -> Result<(), wcslib::Error> {
/// let cards = header::cards([
///     "CTYPE1  = 'RA---TAN'",
///     "CTYPE2  = 'DEC--TAN'",
///     "CTYPE3  = 'FREQ'",
///     "CUNIT3  = 'GHz'",
///     "CRVAL3  = 1.4",
///     "CDELT3  = 0.001",
/// ])?;
/// let wcs = Wcs::from_header_cards(&cards)?;
/// assert_eq!(wcs.naxis(), 3);
/// assert_eq!(wcs.spectral_axis(), Some(2));
/// assert_eq!(wcs.cunit(), ["deg", "deg", "Hz"]);
///
/// let world = wcs.pixel_to_world(&[0.0, 0.0, 2.0], PixelOrigin::OneBased)?;
/// assert!(world.all_valid());
/// assert!((world.values()[2] - 1.402e9).abs() < 1e-3);
/// # Ok(())
/// # }
/// ```
#[doc(alias = "wcsprm")]
#[doc(alias = "wcsfree")]
pub struct Wcs {
    params: WcsParams,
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
        Self { params }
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
    #[must_use]
    pub fn into_params(self) -> WcsParams {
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
    #[doc(alias = "wcssub")]
    #[doc(alias = "wcscopy")]
    pub fn to_params(&self) -> Result<WcsParams, Error> {
        self.params.try_clone()
    }

    /// Copy this WCS, ready for use. Wraps `wcssub` and `wcsset`.
    ///
    /// # Errors
    ///
    /// Returns an error if WCSLIB cannot allocate the copy.
    #[doc(alias = "wcscopy")]
    #[doc(alias = "wcssub")]
    #[doc(alias = "wcsset")]
    pub fn try_clone(&self) -> Result<Self, Error> {
        let mut copy = self.to_params()?.into_wcs()?;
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

    /// Name of the celestial longitude, for example `RA`, `GLON` or `HPLN`.
    ///
    /// This is the first part of the axis type. [`ctype`](WcsParams::ctype) has
    /// all of it, such as `RA---TAN`.
    #[doc(alias = "lngtyp")]
    #[must_use]
    pub fn longitude_name(&self) -> Option<&str> {
        self.longitude_axis()?;
        // SAFETY: the member is an array of 8 characters, unchanged while
        // self is borrowed.
        let field = unsafe { slice(native::wcsr_get_lngtyp(self.as_ptr()), 8) };
        Some(ffi::str_from_field(field))
    }

    /// Name of the celestial latitude, for example `DEC`, `GLAT` or `HPLT`.
    #[doc(alias = "lattyp")]
    #[must_use]
    pub fn latitude_name(&self) -> Option<&str> {
        self.latitude_axis()?;
        // SAFETY: as in longitude_name.
        let field = unsafe { slice(native::wcsr_get_lattyp(self.as_ptr()), 8) };
        Some(ffi::str_from_field(field))
    }

    /// Zero-based index of the first spectral axis. [`Self::spectral`] extracts all of them.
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

    /// WCSLIB's type code of each axis, see [`Axis::code`](crate::Axis::code).
    pub(crate) fn axis_types(&self) -> &[i32] {
        // SAFETY: wcsset allocates naxis values, unchanged while self is
        // borrowed.
        unsafe { slice(native::wcsr_get_types(self.as_ptr()), self.naxis()) }
    }

    /// The bounds checks in use.
    #[must_use]
    pub fn bounds_checks(&self) -> BoundsChecks {
        // SAFETY: self owns a struct that is set up.
        BoundsChecks::from_bits(unsafe { native::wcsr_ops_get_bounds(self.as_ptr()) })
    }

    /// Choose which points the projection rejects. Wraps `wcsbchk`.
    ///
    /// A clone and the operations that derive another WCS keep the choice.
    /// [`WcsParams::into_wcs`] starts with all checks on.
    ///
    /// ```
    /// use wcslib::projection::BoundsChecks;
    /// use wcslib::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let mut wcs = Wcs::builder(2).ctype(["RA---CAR", "DEC--CAR"]).build()?;
    /// // 200 degrees from the reference point is beyond the map of the sky.
    /// let pixel = [200.0, 0.0];
    /// assert!(wcs.pixel_to_world_one(pixel, PixelOrigin::OneBased).is_err());
    /// wcs.set_bounds_checks(BoundsChecks::ALL.without(BoundsChecks::NATIVE_RANGE));
    /// let [longitude, _] = wcs.pixel_to_world_one(pixel, PixelOrigin::OneBased)?;
    /// assert!((longitude - 200.0).abs() < 1e-10);
    /// # Ok(())
    /// # }
    /// ```
    #[doc(alias = "wcsbchk")]
    pub fn set_bounds_checks(&mut self, checks: BoundsChecks) {
        // SAFETY: self owns a struct that is set up, borrowed exclusively.
        unsafe { native::wcsr_ops_set_bounds(self.as_call_ptr(), checks.bits()) }
    }

    /// Everything WCSLIB knows about this WCS as text. Wraps `wcsprt`.
    ///
    /// For diagnostics. The text has one member of the C struct per line,
    /// contains memory addresses and can change between WCSLIB releases.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] without memory for the text.
    #[doc(alias = "wcsprt")]
    pub fn describe(&self) -> Result<String, Error> {
        // SAFETY: self owns a struct that is set up and only read.
        let (status, text) = ffi::describe(|| unsafe { native::wcsr_ops_print(self.as_ptr()) })?;
        WCS.check("wcsprt", status, &ShimError::new())?;
        Ok(text)
    }

    /// Run `change` on a copy. `change` must leave it set up in bypass mode,
    /// as WCSLIB does, or fail.
    pub(crate) fn changed(
        &self,
        function: &'static str,
        change: impl FnOnce(*mut c_void, &mut ShimError) -> c_int,
    ) -> Result<Self, Error> {
        let mut copy = self.try_clone()?;
        WCS.call(function, |error| change(copy.as_call_ptr(), error))?;
        copy.set_bounds_checks(self.bounds_checks());
        Ok(copy)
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
    #[doc(alias = "all_pix2world")]
    #[doc(alias = "wcs_pix2world")]
    #[doc(alias = "pixel_to_world_values")]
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
    #[doc(alias = "all_world2pix")]
    #[doc(alias = "wcs_world2pix")]
    #[doc(alias = "world_to_pixel_values")]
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
    /// use wcslib::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let cube = Wcs::builder(3)
    ///     .ctype(["RA---TAN", "DEC--TAN", "FREQ"])
    ///     .crval([83.0, 22.0, 1.4e9])
    ///     .cdelt([-0.01, 0.01, 1e6])
    ///     .build()?;
    /// let [_ra, _dec, freq] =
    ///     cube.pixel_to_world_one([9.0, 9.0, 2.0], PixelOrigin::OneBased)?;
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
    #[doc(alias = "pixel_to_world_values")]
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
    #[doc(alias = "world_to_pixel_values")]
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
            return Err(Error::invalid("input", "needs one value per axis"));
        }
        if let Some(error) = Status::of_input(&input).error() {
            return Err(error.into());
        }
        // Only pixels have an origin.
        let inverse = direction == Direction::WorldToPixel;
        let offset = origin.offset();
        let (before, after) = if inverse {
            (0.0, offset)
        } else {
            (offset, 0.0)
        };
        let (mut output, mut bits) = ([0.0; N], [0]);
        self.call(
            direction,
            &input.map(|value| value + before),
            &mut output,
            &mut [0.0; N],
            &mut [0.0],
            &mut [0.0],
            &mut bits,
        )?;
        match Status::of_result(bits[0], &output).error() {
            None => Ok(output.map(|value| value - after)),
            Some(error) => Err(error.into()),
        }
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
        status: &mut [Status],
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
        status: &mut [Status],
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
        let mut output = Coordinates::new(input.len(), self.naxis());
        let (values, status) = output.slices();
        self.transform(input, origin, direction, values, status, None)?;
        Ok(output)
    }

    fn allocate_steps(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
    ) -> Result<CoordinateSteps, Error> {
        let mut output = CoordinateSteps::new(input.len(), self.naxis());
        self.transform_steps(input, origin, direction, output.slices())?;
        Ok(output)
    }

    fn transform_steps(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
        output: CoordinateStepsMut<'_>,
    ) -> Result<(), Error> {
        let CoordinateStepsMut {
            values,
            intermediate,
            native,
            status,
        } = output;
        let steps = Some(Steps {
            intermediate,
            native,
        });
        self.transform(input, origin, direction, values, status, steps)
    }

    fn transform(
        &self,
        input: &[f64],
        origin: PixelOrigin,
        direction: Direction,
        output: &mut [f64],
        status: &mut [Status],
        steps: Option<Steps<'_>>,
    ) -> Result<(), Error> {
        let naxis = self.naxis();
        let rows = input.len() / naxis;
        if !input.len().is_multiple_of(naxis) {
            return Err(Error::INCOMPLETE_ROW);
        }
        let steps_match = steps.as_ref().is_none_or(|steps| {
            steps.intermediate.len() == input.len() && steps.native.len() == rows
        });
        if output.len() != input.len() || status.len() != rows || !steps_match {
            return Err(Error::OUTPUT_LENGTH);
        }
        let batch = Batch {
            input,
            offset: origin.offset(),
            direction,
            output,
            status,
            steps,
        };
        // No row of a large WCS fits in the smallest arrays, also if there is none.
        if naxis <= SCRATCH[0] && input.len() <= SCRATCH[0] {
            self.transform_chunks::<{ SCRATCH[0] }>(batch)
        } else if input.len() <= SCRATCH[1] {
            self.transform_chunks::<{ SCRATCH[1] }>(batch)
        } else if input.len() <= SCRATCH[2] {
            self.transform_chunks::<{ SCRATCH[2] }>(batch)
        } else {
            self.transform_chunks::<{ SCRATCH[3] }>(batch)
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
        let mut row_status = [0; SIZE];
        let mut steps = batch.steps;
        let chunk_rows = SIZE / naxis;

        for (chunk, input) in batch.input.chunks(chunk_rows * naxis).enumerate() {
            let rows = input.len() / naxis;
            let first = chunk * chunk_rows;
            let values = first * naxis..(first + rows) * naxis;
            let output = &mut batch.output[values.clone()];
            let status = &mut batch.status[first..first + rows];
            let (intermediate, mut native) = match &mut steps {
                Some(steps) => (
                    &mut steps.intermediate[values],
                    Some(&mut steps.native[first..first + rows]),
                ),
                None => (&mut intermediate[..input.len()], None),
            };
            let (phi, theta) = (&mut phi[..rows], &mut theta[..rows]);
            // WCSLIB leaves these alone without celestial axes.
            phi.fill(f64::NAN);
            theta.fill(f64::NAN);

            let shift = if inverse { 0.0 } else { batch.offset };
            let mut count = pack_finite_rows(input, naxis, shift, &mut finite);
            if count > 0 {
                self.call(
                    batch.direction,
                    &finite[..count * naxis],
                    &mut output[..count * naxis],
                    &mut intermediate[..count * naxis],
                    &mut phi[..count],
                    &mut theta[..count],
                    &mut row_status[..count],
                )?;
            }

            // Move the results to their rows, from the last to the first.
            for (row, values) in input.chunks_exact(naxis).enumerate().rev() {
                let target = row * naxis..(row + 1) * naxis;
                let mut state = Status::of_input(values);
                if state.is_valid() {
                    count -= 1;
                    let source = count * naxis..(count + 1) * naxis;
                    state = Status::of_result(row_status[count], &output[source.clone()]);
                    if count != row {
                        output.copy_within(source.clone(), row * naxis);
                        intermediate.copy_within(source, row * naxis);
                    }
                    if let Some(native) = &mut native {
                        native[row] = [phi[count], theta[count]];
                    }
                }
                status[row] = state;
                if !state.is_valid() {
                    // WCSLIB does not define the values of a flagged row.
                    output[target.clone()].fill(f64::NAN);
                    intermediate[target].fill(f64::NAN);
                    if let Some(native) = &mut native {
                        native[row] = [f64::NAN; 2];
                    }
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
    #[expect(clippy::too_many_arguments, reason = "mirrors the WCSLIB function")]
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
        let count = c_int::try_from(rows)
            .map_err(|_| Error::invalid("input", "has too many rows for one call"))?;
        let inverse = direction == Direction::WorldToPixel;
        // SAFETY: the struct is set up and used by this thread alone. WCSLIB
        // changes only its scratch members and err, see as_call_ptr. The lengths
        // are checked above. u32 and c_int have the same layout.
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
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(self.transform_error(inverse, result))
        }
    }

    /// The error of a transform that failed with this status just before.
    #[cold]
    fn transform_error(&self, inverse: bool, status: c_int) -> Error {
        let mut error = ShimError::new();
        // SAFETY: the struct is initialized, and both pointers are valid.
        unsafe { native::wcsr_last_error(self.as_ptr(), &mut error) };
        let function = if inverse { "wcss2p" } else { "wcsp2s" };
        WCS.error(function, status, &error).into()
    }
}

/// Copy the finite rows of `input`, with `shift` added, to the front of
/// `target`, and count them.
#[expect(
    clippy::inline_always,
    reason = "a call costs 6% of the transform of one row"
)]
#[inline(always)]
fn pack_finite_rows(input: &[f64], naxis: usize, shift: f64, target: &mut [f64]) -> usize {
    let mut count = 0;
    for row in input.chunks_exact(naxis) {
        if row.iter().all(|value| value.is_finite()) {
            let target = &mut target[count * naxis..(count + 1) * naxis];
            for (target, value) in target.iter_mut().zip(row) {
                *target = value + shift;
            }
            count += 1;
        }
    }
    count
}

struct Steps<'a> {
    intermediate: &'a mut [f64],
    native: &'a mut [[f64; 2]],
}

struct Batch<'a> {
    input: &'a [f64],
    offset: f64,
    direction: Direction,
    output: &'a mut [f64],
    status: &'a mut [Status],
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
    /// `PC` unless it is the unit matrix, or the row of `CD` if it is in use.
    /// All values are the normalized ones, see [`Wcs`].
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
        let pc = self.pc();
        let matrix = if self.matrix_form() == MatrixForm::Cd {
            Some((" CD", pc))
        } else {
            columns.push((" CDELT", show(self.cdelt())));
            let is_unit = |(index, &value): (usize, &f64)| {
                value == f64::from(u8::from(index % (naxis + 1) == 0))
            };
            (!pc.iter().enumerate().all(is_unit)).then_some((" PC", pc))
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
    use std::ffi::{c_char, c_double, c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_get_lng(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_lat(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_spec(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_time(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_cubeface(wcs: *const c_void) -> c_int;
        pub fn wcsr_get_lngtyp(wcs: *const c_void) -> *const c_char;
        pub fn wcsr_get_lattyp(wcs: *const c_void) -> *const c_char;
        pub fn wcsr_get_types(wcs: *const c_void) -> *const c_int;
        pub fn wcsr_ops_get_bounds(wcs: *const c_void) -> c_int;
        pub fn wcsr_ops_set_bounds(wcs: *mut c_void, bounds: c_int);
        pub fn wcsr_ops_print(wcs: *const c_void) -> c_int;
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
        ) -> c_int;
        pub fn wcsr_last_error(wcs: *const c_void, error: *mut ShimError);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::LibraryError;

    /// The public API does not get here, because every `Wcs` is set up.
    #[test]
    fn a_failed_transform_has_the_message_of_wcslib() {
        let mut wcs = Wcs::builder(2).build().unwrap();
        // WCSLIB repeats the setup in the transform, where these axes fail with
        // a text of their own.
        wcs.params.set_ctype(&["RA---TAN", "X"]).unwrap();
        for (inverse, name) in [(false, "wcsp2s"), (true, "wcss2p")] {
            let result = if inverse {
                wcs.world_to_pixel_one([1.0, 2.0], PixelOrigin::OneBased)
            } else {
                wcs.pixel_to_world_one([1.0, 2.0], PixelOrigin::OneBased)
            };
            let Err(Error::Library(LibraryError {
                function, message, ..
            })) = result
            else {
                panic!("{result:?}");
            };
            assert_eq!(function, name);
            assert!(message.contains("Unmatched celestial axes"), "{message}");
        }
    }
}
