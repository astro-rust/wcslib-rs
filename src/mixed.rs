//! Solutions for a pixel coordinate and a sky coordinate together. Wraps
//! `wcsmix` of `wcs.h`.
//!
//! [`Wcs::solve_mixed`] does the work, for example to label the edge of a map.
//! This module holds its types.

use std::ffi::c_int;

use crate::coordinates::PixelOrigin;
use crate::error::{CoordinateError, Error};
use crate::ffi::ShimError;
use crate::wcs::{Wcs, check_status};

/// The element of the pixel coordinate that is given to [`Wcs::solve_mixed`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KnownPixel {
    /// Zero-based index of the pixel axis.
    pub axis: usize,
    /// Pixel coordinate on this axis.
    pub value: f64,
}

/// The celestial coordinate that is given to [`Wcs::solve_mixed`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum KnownCelestial {
    /// The longitude is given, the latitude is unknown.
    Longitude,
    /// The latitude is given, the longitude is unknown.
    Latitude,
}

/// Search interval of [`Wcs::solve_mixed`] for the unknown celestial
/// coordinate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MixedSearch {
    span: [f64; 2],
    step: Option<f64>,
    halvings: u8,
}

impl MixedSearch {
    /// Search between two values in degrees, in any order.
    ///
    /// The solution lies in this interval, also for longitudes such as
    /// `[240.0, 480.0]`. Use a narrow interval to choose between several
    /// solutions.
    pub fn new(span: [f64; 2]) -> Self {
        Self {
            span,
            step: None,
            halvings: 5,
        }
    }

    /// Set the first step size in degrees. The default is a tenth of the
    /// interval, at most 1°.
    ///
    /// The work grows with the width of the interval divided by the step, and
    /// each halving doubles it. The smallest step, 1e-9°, is only for
    /// intervals of similar size: over some degrees it practically never ends.
    #[must_use]
    pub fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    /// Set how often to halve the step if there is no solution yet. WCSLIB
    /// limits the number to the range from 5, the default, to 10.
    #[must_use]
    pub fn halvings(mut self, halvings: u8) -> Self {
        self.halvings = halvings;
        self
    }

    /// Check the interval. WCSLIB needs steps that change a value of the
    /// size of the limits, also after ten halvings.
    fn check(&self, known: KnownCelestial) -> Result<(), Error> {
        const MIN_STEP: f64 = 1e-9;
        let limit = match known {
            KnownCelestial::Longitude => 90.0,
            KnownCelestial::Latitude => 720.0,
        };
        if !self.span.iter().all(|value| value.abs() <= limit) {
            return Err(Error::invalid(
                "search",
                "is outside ±90° in latitude or ±720° in longitude",
            ));
        }
        let width = (self.span[1] - self.span[0]).abs();
        let step = match self.step {
            Some(step) => step,
            None if width == 0.0 => 1.0,
            None => width / 10.0,
        };
        if step.is_finite() && step >= MIN_STEP {
            Ok(())
        } else {
            Err(Error::invalid(
                "search",
                "has a step smaller than 1e-9 degrees",
            ))
        }
    }
}

/// A complete coordinate found by [`Wcs::solve_mixed`].
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct MixedSolution {
    /// World coordinate, `naxis` values in the units of
    /// [`cunit`](crate::WcsParams::cunit).
    pub world: Vec<f64>,
    /// Pixel coordinate, `naxis` values.
    pub pixel: Vec<f64>,
    /// Intermediate world coordinate, `naxis` values.
    pub intermediate: Vec<f64>,
    /// Native `[longitude, latitude]` in degrees.
    pub native: [f64; 2],
}

impl Wcs {
    /// Find the coordinate with a given pixel coordinate element and a given
    /// celestial longitude or latitude. Wraps `wcsmix`.
    ///
    /// Typical use: where does the parallel at 30° cross the left edge of an
    /// image? `pixel` is the given element of the pixel coordinate. `world` holds `naxis`
    /// values in FITS axis order and the units of
    /// [`cunit`](crate::WcsParams::cunit). Its element of the unknown celestial
    /// coordinate is ignored.
    ///
    /// WCSLIB searches in steps through the interval of `search` and returns
    /// one solution, also if there are several. This takes many evaluations
    /// of the transformation.
    ///
    /// ```
    /// use wcslib_rust::mixed::{KnownCelestial, KnownPixel, MixedSearch};
    /// use wcslib_rust::{PixelOrigin, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(2)?;
    /// params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
    /// params.set_crpix(&[100.5, 100.5])?;
    /// params.set_crval(&[45.0, 30.0])?;
    /// params.set_cdelt(&[-0.1, 0.1])?;
    /// let wcs = params.into_wcs()?;
    /// let edge = wcs.solve_mixed(
    ///     KnownPixel { axis: 0, value: 0.5 },
    ///     KnownCelestial::Latitude,
    ///     &[0.0, 30.0],
    ///     MixedSearch::new([45.0, 65.0]),
    ///     PixelOrigin::OneBased,
    /// )?;
    /// assert!((edge.pixel[0] - 0.5).abs() < 1e-9);
    /// assert!((edge.world[0] - 56.45).abs() < 0.05);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if an argument does not fit the
    /// WCS or is not finite, or the search interval or step is out of range.
    /// Returns [`Error::Coordinate`] if a given world coordinate on another axis
    /// has no pixel. Returns [`Error::Unsupported`] without a celestial projection. Returns [`Error::Library`]
    /// with [`NoSolution`](crate::error::ErrorKind::NoSolution), or with
    /// [`InvalidWorld`](crate::error::ErrorKind::InvalidWorld) if the search meets a
    /// position that the projection does not cover.
    #[doc(alias = "wcsmix")]
    pub fn solve_mixed(
        &self,
        pixel: KnownPixel,
        known: KnownCelestial,
        world: &[f64],
        search: MixedSearch,
        origin: PixelOrigin,
    ) -> Result<MixedSolution, Error> {
        let [longitude, latitude] = self.projected_axes()?;
        let KnownPixel {
            axis: pixel_axis,
            value: pixel,
        } = pixel;
        let naxis = self.naxis();
        let mut world = world.to_vec();
        if world.len() != naxis || pixel_axis >= naxis {
            return Err(Error::invalid(
                "world, pixel",
                "do not match the number of axes",
            ));
        }
        world[match known {
            KnownCelestial::Longitude => latitude,
            KnownCelestial::Latitude => longitude,
        }] = 0.0;
        if !pixel.is_finite() || !world.iter().all(|value| value.is_finite()) {
            return Err(Error::invalid("world, pixel", "need finite values"));
        }
        if world[latitude].abs() > 90.0 {
            return Err(Error::invalid("world", "has a latitude outside ±90°"));
        }
        search.check(known)?;

        let offset = origin.offset();
        let mut solution = MixedSolution {
            world,
            pixel: vec![0.0; naxis],
            intermediate: vec![0.0; naxis],
            native: [0.0; 2],
        };
        solution.pixel[pixel_axis] = pixel + offset;
        let [phi, theta] = &mut solution.native;
        let mut error = ShimError::new();
        // SAFETY: the struct is set up and used by this thread alone, and
        // the call changes nothing in it but its error records. The vectors
        // hold naxis values and pixel_axis is below naxis.
        let status = unsafe {
            native::wcsr_ops_mix(
                self.as_call_ptr(),
                pixel_axis as c_int,
                c_int::from(known == KnownCelestial::Latitude),
                search.span.as_ptr(),
                search.step.unwrap_or(0.0),
                c_int::from(search.halvings),
                solution.world.as_mut_ptr(),
                phi,
                theta,
                solution.intermediate.as_mut_ptr(),
                solution.pixel.as_mut_ptr(),
                &mut error,
            )
        };
        check_status("wcsmix", status, error)?;
        // For example a world coordinate without a pixel on another axis.
        let found = [&solution.world, &solution.pixel, &solution.intermediate];
        let found = found.into_iter().flatten().chain(&solution.native);
        if !found.into_iter().all(|value| value.is_finite()) {
            return Err(Error::Coordinate(CoordinateError::NonFiniteOutput));
        }
        for value in &mut solution.pixel {
            *value -= offset;
        }
        Ok(solution)
    }
}

mod native {
    use std::ffi::{c_double, c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_ops_mix(
            wcs: *mut c_void,
            pixel_axis: c_int,
            latitude_given: c_int,
            span: *const c_double,
            step: c_double,
            halvings: c_int,
            world: *mut c_double,
            phi: *mut c_double,
            theta: *mut c_double,
            intermediate: *mut c_double,
            pixel: *mut c_double,
            error: *mut ShimError,
        ) -> c_int;
    }
}
