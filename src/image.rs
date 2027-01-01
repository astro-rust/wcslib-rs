//! Quantities of an image that follow from its WCS: pixel scales, footprint,
//! slices, and pixels of another image.
//!
//! | Question | At the reference pixel, without distortion | At any pixel, with everything |
//! | --- | --- | --- |
//! | Pixel matrix | [`Linear::pixel_scale_matrix`] | [`Wcs::pixel_derivatives`], [`CelestialWcs::pixel_derivatives`] |
//! | Pixel size | [`Linear::pixel_scales`], [`CelestialWcs::pixel_scales`] | [`CelestialWcs::pixel_scales_at`] |
//! | Pixel area | [`CelestialWcs::pixel_area`] | [`CelestialWcs::pixel_area_at`] |
//! | Square pixels | [`CelestialWcs::has_square_pixels`] | |
//!
//! | Task | Method |
//! | --- | --- |
//! | Corners or outline of an image on the sky | [`CelestialWcs::footprint`], [`CelestialWcs::footprint_outline`] |
//! | WCS of a cut-out or of binned pixels | [`Wcs::slice`], [`CelestialWcs::slice`] |
//! | Pixels of another image at the same position | [`Wcs::pixel_to_pixel`], [`CelestialWcs::pixel_to_pixel`] |
//! | Which world axis depends on which pixel axis | [`Wcs::axis_correlation`] |
//!
//! They correspond to methods of `astropy.wcs.WCS` and functions of
//! `astropy.wcs.utils`, and are computed from the results of WCSLIB.
//!
//! ```
//! use wcslib::image::{ImageCorners, PixelSlice};
//! use wcslib::{CelestialWcs, PixelOrigin, Wcs};
//!
//! # fn main() -> Result<(), wcslib::Error> {
//! let wcs = CelestialWcs::try_from(
//!     Wcs::builder(2)
//!         .ctype(["RA---TAN", "DEC--TAN"])
//!         .crpix([50.5, 50.5])
//!         .crval([83.0, 22.0])
//!         .cdelt([-0.01, 0.01])
//!         .build()?,
//! )?;
//! assert_eq!(wcs.pixel_scales(), [0.01, 0.01]);
//! let corners = wcs.footprint([100, 100], ImageCorners::PixelEdges)?;
//! assert!(corners.all_valid());
//!
//! // The WCS of `data[20:, 10:]` in NumPy.
//! let cutout = wcs.slice(&[PixelSlice::new(10.0), PixelSlice::new(20.0)])?;
//! let origin = PixelOrigin::ZeroBased;
//! let [ra, _] = cutout.pixel_to_world_one([0.0, 0.0], origin)?;
//! let [expected, _] = wcs.pixel_to_world_one([10.0, 20.0], origin)?;
//! assert!((ra - expected).abs() < 1e-12);
//! # Ok(())
//! # }
//! ```

use crate::axis::AxisKind;
use crate::celestial_wcs::CelestialWcs;
use crate::coordinates::{Coordinates, PixelOrigin, Points, Status};
use crate::distortion::{Distortion, DistortionParams, Record, RecordValue};
use crate::error::{CoordinateError, Error, Unsupported};
use crate::ffi::WCS;
use crate::linear::Linear;
use crate::wcs::Wcs;

/// Which points [`CelestialWcs::footprint`] takes as the corners of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ImageCorners {
    /// The centers of the pixels in the corners.
    PixelCenters,
    /// The outer corners of these pixels, so that the footprint covers the
    /// whole image.
    PixelEdges,
}

/// Part of a pixel axis for [`Wcs::slice`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PixelSlice {
    start: f64,
    step: f64,
}

impl PixelSlice {
    /// Start at this pixel, counted from 0, and keep the pixel size.
    ///
    /// A negative start adds pixels before the first one.
    #[must_use]
    pub fn new(start: f64) -> Self {
        Self { start, step: 1.0 }
    }

    /// Make each new pixel cover `step` old ones.
    ///
    /// The first new pixel covers the old pixels `start` to `start + step - 1`.
    /// The new pixel `p` has its center at the old pixel
    /// `start + step * (p + 0.5) - 0.5`, both counted from 0. This is right for
    /// pixels that are summed or averaged, and what `astropy.wcs.WCS.slice` does.
    ///
    /// For an array that keeps only every `step`-th pixel, subtract
    /// `(step - 1) / 2` from the start. The center of the new pixel `p` is then
    /// that of the old pixel `start + step * p`.
    #[must_use]
    pub fn step(mut self, step: f64) -> Self {
        self.step = step;
        self
    }
}

/// `CDELTi` times `PCi_j`.
fn scale_matrix(cdelt: &[f64], pc: &[f64]) -> Vec<f64> {
    let naxis = cdelt.len();
    let rows = pc.chunks_exact(naxis).zip(cdelt);
    rows.flat_map(|(row, cdelt)| row.iter().map(move |pc| cdelt * pc))
        .collect()
}

/// Lengths of the columns of a square matrix.
fn column_lengths(matrix: &[f64], naxis: usize) -> Vec<f64> {
    (0..naxis)
        .map(|column| {
            let elements = matrix.iter().skip(column).step_by(naxis);
            elements.fold(0.0, |length: f64, element| length.hypot(*element))
        })
        .collect()
}

impl Linear {
    /// The size of a pixel on each world axis: `CDELTi` times `PCi_j`.
    ///
    /// One row per world axis and one column per pixel axis, in row-major
    /// order and in units of the world axis per pixel. Distortions are not
    /// included. [`Self::matrix`] is the same without a sequent distortion.
    ///
    /// ```
    /// use wcslib::linear::Linear;
    ///
    /// let linear = Linear::new(&[1.0, 1.0], &[0.0, -2.0, 1.0, 0.0], &[0.5, 3.0])?;
    /// assert_eq!(linear.pixel_scale_matrix(), [0.0, -1.0, 3.0, 0.0]);
    /// assert_eq!(linear.pixel_scales(), [3.0, 1.0]);
    /// # Ok::<(), wcslib::Error>(())
    /// ```
    #[must_use]
    pub fn pixel_scale_matrix(&self) -> Vec<f64> {
        scale_matrix(self.cdelt(), self.pc())
    }

    /// The length of a step of one pixel along each pixel axis, without
    /// distortions: the lengths of the columns of [`Self::pixel_scale_matrix`].
    ///
    /// The result has a meaning only for axes with the same unit, or if each
    /// world axis depends on one pixel axis.
    #[doc(alias = "proj_plane_pixel_scales")]
    #[doc(alias = "non_celestial_pixel_scales")]
    #[must_use]
    pub fn pixel_scales(&self) -> Vec<f64> {
        column_lengths(&self.pixel_scale_matrix(), self.naxis())
    }
}

/// Largest distance from the pixel for a numerical derivative.
const HALF_STEP: f64 = 0.5;

/// Offsets for one derivative, in pixels.
const OFFSETS: [f64; 4] = [HALF_STEP, -HALF_STEP, HALF_STEP / 2.0, -HALF_STEP / 2.0];

/// The derivative from the differences over the whole and the half distance, each
/// between the two sides. Errors of the second order cancel.
fn derivative(whole: f64, half: f64) -> f64 {
    (4.0 * half / HALF_STEP - whole / (2.0 * HALF_STEP)) / 3.0
}

/// Most points that [`CelestialWcs::footprint_outline`] takes per side.
const MAX_POINTS_PER_SIDE: usize = 1_000_000;

/// Points at all [`OFFSETS`] on each axis, then the center to check its validity.
fn stencil(pixel: &[f64]) -> Vec<f64> {
    let rows = OFFSETS.len() * pixel.len() + 1;
    let mut points = Vec::with_capacity(rows * pixel.len());
    for axis in 0..pixel.len() {
        for offset in OFFSETS {
            let start = points.len();
            points.extend_from_slice(pixel);
            points[start + axis] += offset;
        }
    }
    points.extend_from_slice(pixel);
    points
}

/// The error of the first invalid row, if there is one.
fn check_rows(status: &[Status]) -> Result<(), Error> {
    match status.iter().find_map(|status| status.error()) {
        Some(error) => Err(error.into()),
        None => Ok(()),
    }
}

impl Wcs {
    /// The partial derivatives of the world with respect to the pixel
    /// coordinates at one pixel, through the whole transformation.
    ///
    /// One row per world axis and one column per pixel axis, in row-major
    /// order and in units of the world axis per pixel. The derivatives are
    /// numerical, from points within half a pixel on both sides. Longitudes
    /// of a projection are compared the short way around the circle.
    ///
    /// Close to a pole of the sky, the longitude changes fast and its
    /// derivative has no use. See [`CelestialWcs::pixel_scales_at`].
    ///
    /// ```
    /// use wcslib::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// // 5 MHz per pixel.
    /// let wcs = Wcs::builder(1).ctype(["FREQ"]).crval([1.4e9]).cdelt([5e6]).build()?;
    /// let derivatives = wcs.pixel_derivatives(&[20.0], PixelOrigin::ZeroBased)?;
    /// assert!((derivatives[0] - 5e6).abs() < 1e-3);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless the pixel has one value per
    /// axis, [`Error::Coordinate`] if the pixel or a point next to it is
    /// invalid or the result is not finite, and [`Error::Library`] if WCSLIB
    /// fails otherwise.
    #[doc(alias = "local_partial_pixel_derivatives")]
    pub fn pixel_derivatives(&self, pixel: &[f64], origin: PixelOrigin) -> Result<Vec<f64>, Error> {
        let naxis = self.naxis();
        if pixel.len() != naxis {
            return Err(Error::invalid("pixel", "needs one value per axis"));
        }
        let world = self.pixel_to_world(&stencil(pixel), origin)?;
        check_rows(world.status())?;
        let circle = self.projected_axes().ok().map(|[longitude, _]| longitude);
        Self::derivative_matrix(world.values(), naxis, circle)
    }

    /// Differentiate the transformed stencil, wrapping the projected longitude.
    fn derivative_matrix(
        world: &[f64],
        naxis: usize,
        circle: Option<usize>,
    ) -> Result<Vec<f64>, Error> {
        let value = |axis: usize, point: usize, row: usize| {
            world[(axis * OFFSETS.len() + point) * naxis + row]
        };
        let mut matrix = Vec::with_capacity(naxis * naxis);
        for row in 0..naxis {
            for axis in 0..naxis {
                let [whole, half] = [0, 2].map(|point| {
                    let difference = value(axis, point, row) - value(axis, point + 1, row);
                    if circle == Some(row) {
                        difference - 360.0 * (difference / 360.0).round()
                    } else {
                        difference
                    }
                });
                matrix.push(derivative(whole, half));
            }
        }
        if matrix.iter().all(|element| element.is_finite()) {
            Ok(matrix)
        } else {
            Err(CoordinateError::NonFiniteOutput.into())
        }
    }

    /// The WCS of a part of the image, or of binned pixels.
    ///
    /// `slices` has one element per pixel axis, in the order of the FITS axes.
    /// This is the reverse of the order in NumPy. See [`PixelSlice::step`] for
    /// the convention of a step.
    ///
    /// The result describes the same positions, with all distortions and
    /// lookup tables. The matrix has the form `PCi_j` after a step.
    ///
    /// A start is not limited to the image, because a WCS does not know the size
    /// of its image here. Astropy limits it to `NAXISn` if the header has it.
    ///
    /// ```
    /// use wcslib::image::PixelSlice;
    /// use wcslib::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let spectrum = Wcs::builder(1).ctype(["FREQ"]).crval([1.4e9]).cdelt([1e6]).build()?;
    /// // Mean of the channels 10 to 13, 14 to 17 and so on.
    /// let binned = spectrum.slice(&[PixelSlice::new(10.0).step(4.0)])?;
    /// let origin = PixelOrigin::ZeroBased;
    /// let [first] = binned.pixel_to_world_one([0.0], origin)?;
    /// let [expected] = spectrum.pixel_to_world_one([11.5], origin)?;
    /// assert!((first - expected).abs() < 1e-3);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] unless there is one slice per axis
    /// with a finite start and a positive step. Returns
    /// [`Error::Unsupported`] for a step together with a distortion before the
    /// matrix, such as SIP, whose coefficients depend on the pixel size.
    pub fn slice(&self, slices: &[PixelSlice]) -> Result<Self, Error> {
        if slices.len() != self.naxis() {
            return Err(Error::invalid("slices", "need one element per axis"));
        }
        let is_valid = |slice: &PixelSlice| {
            slice.start.is_finite() && slice.step.is_finite() && slice.step > 0.0
        };
        if !slices.iter().all(is_valid) {
            return Err(Error::invalid(
                "slices",
                "need a finite start and a positive step",
            ));
        }
        let is_resampled = slices.iter().any(|slice| slice.step != 1.0);
        let prior = self.prior_distortion();
        if is_resampled && prior.is_some() {
            return Err(Error::Unsupported(Unsupported::ResampledDistortion));
        }

        let mut params = self.to_params()?;
        let crpix: Vec<f64> = self
            .crpix()
            .iter()
            .zip(slices)
            .map(|(crpix, slice)| {
                if slice.step == 1.0 {
                    crpix - slice.start
                } else {
                    (crpix - slice.start - 0.5) / slice.step + 0.5
                }
            })
            .collect();
        params.set_crpix(&crpix)?;
        if is_resampled {
            let steps = slices.iter().map(|slice| slice.step).cycle();
            let pc: Vec<f64> = self
                .pc()
                .iter()
                .zip(steps)
                .map(|(pc, step)| pc * step)
                .collect();
            params.set_pc(&pc)?;
        }
        if let Some(mut prior) = prior {
            shift(&mut prior, slices);
            let distortion = Distortion::new(&prior)?;
            // SAFETY: both structs are valid, and params is exclusive. The
            // shim copies the distortion.
            WCS.call("lindist", |error| unsafe {
                native::wcsr_wcs_set_prior(params.as_mut_ptr(), distortion.as_ptr(), error)
            })?;
        }
        let mut wcs = params.into_wcs()?;
        wcs.set_bounds_checks(self.bounds_checks());
        Ok(wcs)
    }

    /// The pixels of another image at the positions of pixels of this one:
    /// [`pixel_to_world`](Self::pixel_to_world) of this WCS, then
    /// [`world_to_pixel`](Self::world_to_pixel) of `other`.
    ///
    /// Both have the same world axes in the same order. This crate does not
    /// convert between celestial systems, spectral variables or frames. Use
    /// [`change_celestial_system`](Self::change_celestial_system),
    /// [`translate_spectral`](Self::translate_spectral) or
    /// [`select_axes`](Self::select_axes) first.
    ///
    /// World values pass unchanged between the two steps. For spectral axes
    /// check the frame (`SPECSYS`) and rest frequency or wavelength yourself.
    /// For time axes check the time scale (`TIMESYS`), reference time (`MJDREF`,
    /// `JDREF` or `DATEREF`) and reference position (`TREFPOS`). Check the offset
    /// `TIMEOFFS` in tables. `TIMEUNIT` gives the unit of this offset and of
    /// time axes without `CUNITi`. This method does not compare these keywords.
    ///
    /// A row is invalid if one of the two steps fails. Its status has the error
    /// of that step. All its elements are flagged if it is the second one.
    ///
    /// ```
    /// use wcslib::{PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let fine = Wcs::builder(1).ctype(["FREQ"]).crval([1.4e9]).cdelt([1e6]).build()?;
    /// let coarse = Wcs::builder(1).ctype(["FREQ"]).crval([1.4e9]).cdelt([4e6]).build()?;
    /// let pixels = fine.pixel_to_pixel(&coarse, &[8.0], PixelOrigin::OneBased)?;
    /// assert!((pixels.values()[0] - 2.0).abs() < 1e-9);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// These two axes count seconds from reference times one day apart.
    /// The instant at pixel 90,000 of the first image falls at pixel 3,600 of
    /// the second. The method ignores the difference in reference times.
    ///
    /// ```
    /// use wcslib::{PixelOrigin, Wcs, header};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let axis = |reference: &str| {
    ///     Wcs::from_header_cards(&header::cards([
    ///         "CTYPE1  = 'TIME'", "CUNIT1  = 's'", "TIMESYS = 'TT'", reference,
    ///     ])?)
    /// };
    /// let first = axis("MJDREF  = 60000.0")?;
    /// let second = axis("MJDREF  = 60001.0")?;
    /// assert_ne!(first.time_keywords().mjdrefi, second.time_keywords().mjdrefi);
    /// let pixels = first.pixel_to_pixel(&second, &[90_000.0], PixelOrigin::OneBased)?;
    /// assert_eq!(pixels.values(), [90_000.0]);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the number of axes, their kinds
    /// (the first four characters of `CTYPEi`) or their units differ. For
    /// equatorial, ecliptic and helioecliptic axes, `RADESYS` and `EQUINOX`
    /// must also agree. The error says which differs. Also returns the
    /// errors of the two steps.
    pub fn pixel_to_pixel(
        &self,
        other: &Self,
        pixels: &[f64],
        origin: PixelOrigin,
    ) -> Result<Coordinates, Error> {
        self.check_same_world(other)?;
        let world = self.pixel_to_world(pixels, origin)?;
        let mut output = other.world_to_pixel(world.values(), origin)?;
        combine(world.status(), output.slices().1, self.naxis());
        Ok(output)
    }

    /// Check that world coordinates of this WCS are valid input for `other`.
    fn check_same_world(&self, other: &Self) -> Result<(), Error> {
        let differs = |reason| Err(Error::invalid("other", reason));
        if self.naxis() != other.naxis() {
            return differs("has a different number of axes");
        }
        let names = |wcs: &Self| -> Vec<String> {
            let name = |ctype: &&str| ctype.chars().take(4).collect::<String>();
            wcs.ctype()
                .iter()
                .map(|ctype| name(ctype).trim_end_matches('-').to_owned())
                .collect()
        };
        if names(self) != names(other) {
            return differs("has other world axes (CTYPE)");
        }
        if self.cunit() != other.cunit() {
            return differs("has other units (CUNIT)");
        }
        self.check_same_sky(other)
    }

    /// Check that the celestial axes, if there are any, are of one system.
    fn check_same_sky(&self, other: &Self) -> Result<(), Error> {
        let differs = |reason| Err(Error::invalid("other", reason));
        // The name of the latitude belongs to that of the longitude.
        if self.longitude_name() != other.longitude_name() {
            return differs("has another celestial system (CTYPE)");
        }
        // Other systems, such as GLON, need no more keywords.
        if matches!(self.longitude_name(), Some("RA" | "ELON" | "HLON")) {
            if self.radesys() != other.radesys() {
                return differs("has another reference system (RADESYS)");
            }
            // WCSLIB removes the equinox of ICRS.
            if self.equinox() != other.equinox() {
                return differs("has another equinox (EQUINOX)");
            }
        }
        Ok(())
    }

    /// Which world axis can depend on which pixel axis.
    ///
    /// One row per world axis and one column per pixel axis, in row-major
    /// order. An element is `true` if the matrix `PCi_j` is not zero there. The
    /// celestial axes depend on all pixel axes of each other, and so do the
    /// axes that share a lookup table. With a distortion all elements are
    /// `true`.
    ///
    /// ```
    /// use wcslib::Wcs;
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let cube = Wcs::builder(3).ctype(["RA---TAN", "DEC--TAN", "FREQ"]).build()?;
    /// assert_eq!(cube.axis_correlation(), [
    ///     true, true, false,
    ///     true, true, false,
    ///     false, false, true,
    /// ]);
    /// # Ok(())
    /// # }
    /// ```
    #[doc(alias = "axis_correlation_matrix")]
    #[must_use]
    pub fn axis_correlation(&self) -> Vec<bool> {
        let naxis = self.naxis();
        if self.has_distortion() {
            return vec![true; naxis * naxis];
        }
        let mut matrix: Vec<bool> = self.pc().iter().map(|&element| element != 0.0).collect();
        let is_celestial = |kind| {
            matches!(
                kind,
                AxisKind::Longitude | AxisKind::Latitude | AxisKind::CubeFace
            )
        };
        let axes = self.axes();
        let celestial: Vec<usize> = (0..naxis)
            .filter(|&axis| is_celestial(axes[axis].kind))
            .collect();
        for group in self.table_axes().into_iter().chain([celestial]) {
            for column in 0..naxis {
                let any = group.iter().any(|row| matrix[row * naxis + column]);
                for row in &group {
                    matrix[row * naxis + column] = any;
                }
            }
        }
        matrix
    }
}

/// Move the pixels of a distortion before the matrix. It has its own reference
/// pixel in the records `OFFSET.j`, with a default of 0.
fn shift(prior: &mut DistortionParams, slices: &[PixelSlice]) {
    for function in prior.axes.iter_mut().flatten() {
        let number =
            |value: Option<RecordValue>, default: f64| value.map_or(default, RecordValue::as_f64);
        let variables = number(function.get("NAXES"), 0.0) as usize;
        for variable in 1..=variables.min(slices.len()) {
            let pixel_axis =
                number(function.get(&format!("AXIS.{variable}")), variable as f64) as usize;
            let Some(slice) = pixel_axis.checked_sub(1).and_then(|axis| slices.get(axis)) else {
                continue;
            };
            let field = format!("OFFSET.{variable}");
            let value = (number(function.get(&field), 0.0) - slice.start).into();
            match function
                .records
                .iter_mut()
                .rfind(|record| record.field == field)
            {
                Some(record) => record.value = value,
                None => function.records.push(Record { field, value }),
            }
        }
    }
}

/// Status of two steps in a row, where that of the second is in `second`.
fn combine(first: &[Status], second: &mut [Status], naxis: usize) {
    for (first, second) in first.iter().zip(second) {
        *second = if first.is_valid() {
            second.for_whole_row(naxis)
        } else {
            *first
        };
    }
}

/// A point on the unit sphere.
fn unit_vector([longitude, latitude]: [f64; 2]) -> [f64; 3] {
    let (sin_lon, cos_lon) = longitude.to_radians().sin_cos();
    let (sin_lat, cos_lat) = latitude.to_radians().sin_cos();
    [cos_lat * cos_lon, cos_lat * sin_lon, sin_lat]
}

fn length([x, y, z]: [f64; 3]) -> f64 {
    x.hypot(y).hypot(z)
}

impl CelestialWcs {
    /// [`Linear::pixel_scale_matrix`] of the image, `[[a, b], [c, d]]`.
    fn scale_matrix(&self) -> [[f64; 2]; 2] {
        let (cdelt, pc) = (self.as_wcs().cdelt(), self.as_wcs().pc());
        [0, 1].map(|row| [0, 1].map(|column| cdelt[row] * pc[2 * row + column]))
    }

    /// The size of a pixel along each pixel axis in degrees, in the plane of
    /// projection and without distortion.
    ///
    /// This is the size on the sky at the reference point of most projections.
    /// For other places, and with a distortion, see [`Self::pixel_scales_at`].
    ///
    /// ```
    /// use wcslib::{CelestialWcs, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).cdelt([-0.25, 0.5]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// assert_eq!(wcs.pixel_scales(), [0.25, 0.5]);
    /// assert_eq!(wcs.pixel_area(), 0.125);
    /// assert!(!wcs.has_square_pixels(1e-5));
    /// # Ok(())
    /// # }
    /// ```
    #[doc(alias = "proj_plane_pixel_scales")]
    #[must_use]
    pub fn pixel_scales(&self) -> [f64; 2] {
        let [[a, b], [c, d]] = self.scale_matrix();
        [a.hypot(c), b.hypot(d)]
    }

    /// The area of a pixel in square degrees, in the plane of projection and
    /// without distortion. See [`Self::pixel_scales`].
    #[doc(alias = "proj_plane_pixel_area")]
    #[must_use]
    pub fn pixel_area(&self) -> f64 {
        let [[a, b], [c, d]] = self.scale_matrix();
        (a * d - b * c).abs()
    }

    /// Whether pixels are squares in the plane of projection: the two pixel
    /// axes have the same scale and a right angle, and there is no distortion.
    ///
    /// The matrix of the pixel scales times its transpose, divided by the area
    /// of a pixel, is then the unit matrix. Each absolute difference must be
    /// strictly below `tolerance`, so use a positive value. Astropy uses 1e-5
    /// by default and returns the opposite answer.
    ///
    /// TPV, TNX, ZPX and DSS are distortions here, but not in Astropy.
    ///
    /// ```
    /// use wcslib::{CelestialWcs, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).cdelt([-0.25, 0.25]);
    /// let image = CelestialWcs::try_from(wcs.build()?)?;
    /// assert!(image.has_square_pixels(1e-5));
    /// assert!(!image.has_square_pixels(0.0));
    /// # Ok(())
    /// # }
    /// ```
    #[doc(alias = "is_proj_plane_distorted")]
    #[must_use]
    pub fn has_square_pixels(&self, tolerance: f64) -> bool {
        let [[a, b], [c, d]] = self.scale_matrix();
        let area = self.pixel_area();
        let errors = [
            (a * a + b * b) / area - 1.0,
            (a * c + b * d) / area,
            (c * c + d * d) / area - 1.0,
        ];
        !self.as_wcs().has_distortion() && errors.iter().all(|error| error.abs() < tolerance)
    }

    /// The partial derivatives of longitude and latitude with respect to the
    /// pixel coordinates at one pixel, in degrees per pixel.
    ///
    /// The first row is for the longitude and the second for the latitude,
    /// with one element per pixel axis. See [`Wcs::pixel_derivatives`].
    ///
    /// ```
    /// use wcslib::{CelestialWcs, PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let wcs = Wcs::builder(2)
    ///     .ctype(["RA---CAR", "DEC--CAR"])
    ///     .cdelt([-0.1, 0.1]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// // Across the longitude 0.
    /// let [lon, lat] = wcs.pixel_derivatives([0.0, 300.0], PixelOrigin::OneBased)?;
    /// assert!((lon[0] + 0.1).abs() < 1e-9 && lon[1].abs() < 1e-9);
    /// assert!((lat[1] - 0.1).abs() < 1e-9 && lat[0].abs() < 1e-9);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Coordinate`] if the pixel or a point next to it is
    /// invalid or the result is not finite, and [`Error::Library`] if WCSLIB
    /// fails otherwise.
    #[doc(alias = "local_partial_pixel_derivatives")]
    pub fn pixel_derivatives(
        &self,
        pixel: [f64; 2],
        origin: PixelOrigin,
    ) -> Result<[[f64; 2]; 2], Error> {
        let sky = self.sky_stencil(pixel, origin)?;
        let circle = self.as_wcs().projected_axes().is_ok().then_some(0);
        let matrix = Wcs::derivative_matrix(sky.values().as_flattened(), 2, circle)?;
        Ok([[matrix[0], matrix[1]], [matrix[2], matrix[3]]])
    }

    /// Transform the stencil in sky order, checking every latitude.
    fn sky_stencil(&self, pixel: [f64; 2], origin: PixelOrigin) -> Result<Points, Error> {
        let points = stencil(&pixel);
        let sky = self.pixel_to_world(points.as_chunks().0, origin)?;
        check_rows(sky.status())?;
        Ok(sky)
    }

    /// Derivatives of the direction to the sky, a unit vector, for a step of
    /// one pixel along each pixel axis. They are finite, as a unit vector is.
    fn direction_derivatives(
        &self,
        pixel: [f64; 2],
        origin: PixelOrigin,
    ) -> Result<[[f64; 3]; 2], Error> {
        let sky = self.sky_stencil(pixel, origin)?;
        let directions: Vec<[f64; 3]> = sky.values().iter().copied().map(unit_vector).collect();
        Ok([0, 1].map(|axis| {
            let at = |point: usize| directions[axis * OFFSETS.len() + point];
            [0, 1, 2].map(|i| derivative(at(0)[i] - at(1)[i], at(2)[i] - at(3)[i]))
        }))
    }

    /// The size on the sky of a step of one pixel along each pixel axis, at one
    /// pixel, in degrees.
    ///
    /// Includes the projection and all distortions. Right also close to a pole,
    /// because it does not use the longitude.
    ///
    /// ```
    /// use wcslib::{CelestialWcs, PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// // At latitude 60, a degree of longitude is half as long.
    /// let wcs = Wcs::builder(2).ctype(["RA---CAR", "DEC--CAR"]).cdelt([-0.1, 0.1]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// let [x, y] = wcs.pixel_scales_at([0.0, 600.0], PixelOrigin::OneBased)?;
    /// assert!((x - 0.05).abs() < 1e-9 && (y - 0.1).abs() < 1e-9);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_derivatives`].
    pub fn pixel_scales_at(&self, pixel: [f64; 2], origin: PixelOrigin) -> Result<[f64; 2], Error> {
        let steps = self.direction_derivatives(pixel, origin)?;
        Ok(steps.map(|step| length(step).to_degrees()))
    }

    /// Local area scale on the sky in square degrees per pixel, from the
    /// direction derivatives used by [`Self::pixel_scales_at`]. A finite pixel
    /// can cover a different area.
    ///
    /// # Errors
    ///
    /// As for [`Self::pixel_derivatives`].
    pub fn pixel_area_at(&self, pixel: [f64; 2], origin: PixelOrigin) -> Result<f64, Error> {
        let [u, v] = self.direction_derivatives(pixel, origin)?;
        // The length of the cross product.
        let area = length([
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ]);
        Ok(area.to_degrees().to_degrees())
    }

    /// The corners on the sky of an image with `shape` pixels, `[NAXIS1, NAXIS2]`.
    ///
    /// The order is the first pixel, the end of the second axis, the last pixel
    /// and the end of the first axis. This is clockwise in an image with its
    /// first pixel at the lower left, and the order of Astropy.
    ///
    /// Each row is `[longitude, latitude]`. Astropy has the order of the FITS
    /// axes instead, which differs if the latitude is the first one.
    ///
    /// A corner outside the projection is an invalid row with NaN. This is so
    /// for all corners of most images of the whole sky.
    ///
    /// ```
    /// use wcslib::image::ImageCorners;
    /// use wcslib::{CelestialWcs, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let wcs = Wcs::builder(2).ctype(["RA---CAR", "DEC--CAR"]).crval([20.0, 0.0]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// let corners = wcs.footprint([10, 5], ImageCorners::PixelCenters)?;
    /// for (corner, expected) in corners.values().iter().zip([
    ///     [21.0, 1.0],
    ///     [21.0, 5.0],
    ///     [30.0, 5.0],
    ///     [30.0, 1.0],
    /// ]) {
    ///     assert!((corner[0] - expected[0]).abs() < 1e-10);
    ///     assert!((corner[1] - expected[1]).abs() < 1e-10);
    /// }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for an image without pixels, and
    /// [`Error::Library`] if WCSLIB fails the whole batch.
    #[doc(alias = "calc_footprint")]
    pub fn footprint(&self, shape: [usize; 2], corners: ImageCorners) -> Result<Points, Error> {
        self.footprint_outline(shape, corners, 1)
    }

    /// The outline of an image on the sky, with `points_per_side` points from
    /// each corner to the next. The order is that of [`Self::footprint`].
    ///
    /// The sides of a wide image are curves on the sky, which the corners do
    /// not show.
    ///
    /// ```
    /// use wcslib::image::ImageCorners;
    /// use wcslib::{CelestialWcs, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let wcs = Wcs::builder(2).ctype(["RA---TAN", "DEC--TAN"]).crval([83.0, 22.0]);
    /// let wcs = CelestialWcs::try_from(wcs.build()?)?;
    /// let outline = wcs.footprint_outline([20, 10], ImageCorners::PixelEdges, 50)?;
    /// assert_eq!(outline.len(), 4 * 50);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// As for [`Self::footprint`], and [`Error::InvalidArgument`] unless
    /// `points_per_side` is 1 to 1 000 000. One point gives the corners.
    pub fn footprint_outline(
        &self,
        shape: [usize; 2],
        corners: ImageCorners,
        points_per_side: usize,
    ) -> Result<Points, Error> {
        if shape.contains(&0) {
            return Err(Error::invalid("shape", "needs at least one pixel per axis"));
        }
        if !(1..=MAX_POINTS_PER_SIDE).contains(&points_per_side) {
            return Err(Error::invalid("points_per_side", "must be 1 to 1000000"));
        }
        let margin = match corners {
            ImageCorners::PixelCenters => 0.0,
            ImageCorners::PixelEdges => 0.5,
        };
        let first = 1.0 - margin;
        let [x, y] = shape.map(|length| length as f64 + margin);
        let corners = [[first, first], [first, y], [x, y], [x, first]];
        let pixels: Vec<[f64; 2]> = (0..4)
            .flat_map(|side| {
                let (from, to) = (corners[side], corners[(side + 1) % 4]);
                (0..points_per_side).map(move |point| {
                    let part = point as f64 / points_per_side as f64;
                    [0, 1].map(|axis| from[axis] + part * (to[axis] - from[axis]))
                })
            })
            .collect();
        self.pixel_to_world(&pixels, PixelOrigin::OneBased)
    }

    /// The WCS of a part of the image, or of binned pixels. See [`Wcs::slice`].
    ///
    /// # Errors
    ///
    /// As for [`Wcs::slice`].
    pub fn slice(&self, slices: &[PixelSlice; 2]) -> Result<Self, Error> {
        self.as_wcs().slice(slices)?.try_into()
    }

    /// The pixels of another image at the positions of pixels of this one.
    ///
    /// The order of the FITS axes of the two can differ. Otherwise as
    /// [`Wcs::pixel_to_pixel`]. This crate does not convert between celestial
    /// systems: use [`Wcs::change_celestial_system`] on one of them first.
    ///
    /// ```
    /// use wcslib::{CelestialWcs, PixelOrigin, Wcs};
    ///
    /// # fn main() -> Result<(), wcslib::Error> {
    /// let image = |ctype, scale| {
    ///     let wcs = Wcs::builder(2).ctype(ctype).crval([30.0, 30.0]).cdelt([scale; 2]);
    ///     CelestialWcs::try_from(wcs.build()?)
    /// };
    /// let first = image(["RA---TAN", "DEC--TAN"], 0.1)?;
    /// let second = image(["DEC--TAN", "RA---TAN"], 0.2)?;
    /// let pixels = first.pixel_to_pixel(&second, &[[2.0, 8.0]], PixelOrigin::OneBased)?;
    /// let [x, y] = pixels.values()[0];
    /// assert!((x - 4.0).abs() < 1e-9 && (y - 1.0).abs() < 1e-9);
    ///
    /// let galactic = image(["GLON-TAN", "GLAT-TAN"], 0.1)?;
    /// assert!(first.pixel_to_pixel(&galactic, &[], PixelOrigin::OneBased).is_err());
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the two have another celestial
    /// system, and says whether this is the `CTYPE`, `RADESYS` or `EQUINOX`.
    /// Also returns the errors of the two steps.
    pub fn pixel_to_pixel(
        &self,
        other: &Self,
        pixels: &[[f64; 2]],
        origin: PixelOrigin,
    ) -> Result<Points, Error> {
        self.as_wcs().check_same_sky(other.as_wcs())?;
        let world = self.pixel_to_world(pixels, origin)?;
        let mut output = other.world_to_pixel(world.values(), origin)?;
        combine(world.status(), output.slices().1, 2);
        Ok(output)
    }
}

mod native {
    use std::ffi::{c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_wcs_set_prior(
            wcs: *mut c_void,
            source: *const c_void,
            error: *mut ShimError,
        ) -> c_int;
    }
}
