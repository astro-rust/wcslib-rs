//! The axes of a WCS: what they are, and taking some of them out.
//!
//! [`Wcs::axes`] describes each axis. [`Wcs::select_axes`] extracts, reorders and adds
//! axes, [`Wcs::celestial`] takes the plane of the sky and [`Wcs::spectral`]
//! the spectral axis.
//!
//! ```
//! use wcslib_rust::axis::AxisKind;
//! use wcslib_rust::{AxisSelector, PixelOrigin, Wcs};
//!
//! # fn main() -> Result<(), wcslib_rust::Error> {
//! // A cube with the spectral axis first.
//! let cube = Wcs::builder(3)
//!     .ctype(["FREQ", "RA---TAN", "DEC--TAN"])
//!     .cunit(["GHz", "deg", "deg"])
//!     .crval([1.4, 83.0, 22.0])
//!     .cdelt([0.001, -0.02, 0.02])
//!     .build()?;
//! assert_eq!(cube.axes()[0].kind, AxisKind::Spectral);
//! assert_eq!(cube.axes()[0].unit, "Hz");
//!
//! // The image plane, and the cube with its spectral axis last.
//! let [_ra, dec] = cube.celestial()?.pixel_to_world_one([0.0, 0.0], PixelOrigin::OneBased)?;
//! assert!((dec - 22.0).abs() < 1e-10);
//! let (reordered, origin) = cube.select_axes(&[AxisSelector::Celestial, AxisSelector::Spectral])?;
//! assert_eq!(reordered.ctype(), ["RA---TAN", "DEC--TAN", "FREQ"]);
//! assert_eq!(origin, [Some(1), Some(2), Some(0)]);
//! # Ok(())
//! # }
//! ```

use std::ffi::c_int;
use std::ptr::{self, NonNull};

use crate::celestial_wcs::CelestialWcs;
use crate::error::{Error, Unsupported};
use crate::ffi::{self, FIELD, ShimError};
use crate::params::{WcsParams, slice};
use crate::wcs::{Wcs, check_status};

/// What an axis measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisKind {
    /// Celestial longitude, such as `RA` or `GLON`.
    Longitude,
    /// Celestial latitude, such as `DEC` or `GLAT`.
    Latitude,
    /// Face number of a quad-cube projection, `CUBEFACE`.
    CubeFace,
    /// Frequency, wavelength, velocity or another spectral variable.
    Spectral,
    /// Time, such as `TIME` or `UTC`.
    Time,
    /// Polarization, `STOKES`.
    Stokes,
    /// Anything else. WCSLIB treats it as a linear axis.
    Other,
}

/// How world coordinates on an axis follow from intermediate ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisAlgorithm {
    /// Linear.
    Linear,
    /// Integer codes, for `STOKES` and `CUBEFACE`.
    Quantized,
    /// A celestial projection, such as `RA---TAN`.
    Projection,
    /// Nonlinear spectral, such as `VOPT-F2W`.
    Spectral,
    /// Logarithmic, `-LOG`.
    Logarithmic,
    /// Lookup table, `-TAB`.
    Tabular,
}

/// Description of one axis of a [`Wcs`]. See [`Wcs::axes`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
#[doc(alias = "types")]
pub struct Axis {
    /// What the axis measures.
    pub kind: AxisKind,
    /// How its world coordinates are computed.
    pub algorithm: AxisAlgorithm,
    /// The axis type `CTYPEi`. Empty if it is not given.
    pub ctype: String,
    /// Unit of the world coordinates. Empty if it is not given.
    ///
    /// WCSLIB converts celestial axes to degrees and spectral axes to SI, so
    /// this can differ from `CUNITi`.
    pub unit: String,
    /// The axis name `CNAMEi`. Empty if it is not given.
    pub name: String,
    /// WCSLIB's four-digit code for the kind and the algorithm.
    ///
    /// The last two digits depend on the kind. See `wcsprm::types` in `wcs.h`.
    pub code: i32,
}

/// Choice of axes for [`Wcs::select_axes`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum AxisSelector<'a> {
    /// The axis with this zero-based index.
    Axis(usize),
    /// The celestial longitude axes.
    #[doc(alias = "WCSSUB_LONGITUDE")]
    Longitude,
    /// The celestial latitude axes.
    #[doc(alias = "WCSSUB_LATITUDE")]
    Latitude,
    /// The `CUBEFACE` axis.
    #[doc(alias = "WCSSUB_CUBEFACE")]
    CubeFace,
    /// Longitude, latitude and `CUBEFACE` axes, in the order of the WCS.
    #[doc(alias = "WCSSUB_CELESTIAL")]
    Celestial,
    /// The spectral axes.
    #[doc(alias = "WCSSUB_SPECTRAL")]
    Spectral,
    /// The `STOKES` axes.
    #[doc(alias = "WCSSUB_STOKES")]
    Stokes,
    /// The time axes.
    #[doc(alias = "WCSSUB_TIME")]
    Time,
    /// All axes of other kinds than these, in the order of the WCS.
    Except(&'a [AxisKind]),
    /// A new linear axis with `CRPIX = 0`, `CRVAL = 0` and `CDELT = 1`.
    New,
}

impl AxisSelector<'_> {
    fn selects(self, kind: AxisKind) -> bool {
        match self {
            Self::Longitude => kind == AxisKind::Longitude,
            Self::Latitude => kind == AxisKind::Latitude,
            Self::CubeFace => kind == AxisKind::CubeFace,
            Self::Celestial => matches!(
                kind,
                AxisKind::Longitude | AxisKind::Latitude | AxisKind::CubeFace
            ),
            Self::Spectral => kind == AxisKind::Spectral,
            Self::Stokes => kind == AxisKind::Stokes,
            Self::Time => kind == AxisKind::Time,
            Self::Except(kinds) => !kinds.contains(&kind),
            Self::Axis(_) | Self::New => false,
        }
    }
}

fn axis_kind(code: i32) -> AxisKind {
    match (code / 1000, code % 10) {
        (1, _) => AxisKind::Stokes,
        (2, 0) => AxisKind::Longitude,
        (2, 1) => AxisKind::Latitude,
        (2, _) => AxisKind::CubeFace,
        (3, _) => AxisKind::Spectral,
        (4, _) => AxisKind::Time,
        _ => AxisKind::Other,
    }
}

fn axis_algorithm(code: i32) -> AxisAlgorithm {
    match code / 100 % 10 {
        1 => AxisAlgorithm::Quantized,
        2 => AxisAlgorithm::Projection,
        3 => AxisAlgorithm::Spectral,
        4 => AxisAlgorithm::Logarithmic,
        5 => AxisAlgorithm::Tabular,
        _ => AxisAlgorithm::Linear,
    }
}

impl Wcs {
    /// Describe each axis, in FITS order. Reads `wcsprm::types`.
    pub fn axes(&self) -> Vec<Axis> {
        self.axis_types()
            .iter()
            .zip(self.ctype())
            .zip(self.cunit())
            .zip(0..)
            .map(|(((&code, ctype), unit), index)| {
                // SAFETY: index is below naxis. The array is null or holds
                // FIELD characters per axis.
                let name = unsafe { slice(native::wcsr_ops_cname(self.as_ptr(), index), FIELD) };
                Axis {
                    kind: axis_kind(code),
                    algorithm: axis_algorithm(code),
                    ctype: ctype.to_owned(),
                    unit: unit.to_owned(),
                    name: ffi::string_from_field(name),
                    code,
                }
            })
            .collect()
    }

    /// Extract, reorder or add axes. Wraps `wcssub`.
    ///
    /// The selectors are applied in order. An axis selected twice appears
    /// once, at its first place, and a selector without a match adds nothing.
    /// The second value says for each new axis from which zero-based axis of
    /// `self` it comes, `None` for [`AxisSelector::New`].
    ///
    /// ```
    /// use wcslib_rust::axis::AxisKind;
    /// use wcslib_rust::{AxisSelector, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(4)?;
    /// params.set_ctype(&["GLON-CAR", "GLAT-CAR", "VRAD", "STOKES"])?;
    /// let wcs = params.into_wcs()?;
    /// let (cube, _) = wcs.select_axes(&[AxisSelector::Except(&[AxisKind::Stokes])])?;
    /// assert_eq!(cube.ctype(), ["GLON-CAR", "GLAT-CAR", "VRAD"]);
    /// let (swapped, _) = wcs.select_axes(&[AxisSelector::Axis(1), AxisSelector::Axis(0)])?;
    /// assert_eq!(swapped.ctype(), ["GLAT-CAR", "GLON-CAR"]);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if an axis does not exist, no axis
    /// is selected or the result has more than 31 axes. Returns
    /// [`Error::Library`] with
    /// [`NonSeparableSubimage`](crate::error::ErrorKind::NonSeparableSubimage) if
    /// the selected axes depend on the others through the matrix, a table or
    /// a distortion, or are a part only of the longitude, latitude and
    /// `CUBEFACE` axes of a quad-cube, and with another kind if they form no valid WCS, such as
    /// a projected longitude without its latitude.
    #[doc(alias = "wcssub")]
    #[doc(alias = "sub")]
    #[doc(alias = "swapaxes")]
    pub fn select_axes(
        &self,
        axes: &[AxisSelector<'_>],
    ) -> Result<(Self, Vec<Option<usize>>), Error> {
        let kinds: Vec<AxisKind> = self
            .axis_types()
            .iter()
            .map(|&code| axis_kind(code))
            .collect();
        let mut origin: Vec<Option<usize>> = Vec::new();
        for &selector in axes {
            let selected = match selector {
                AxisSelector::New => {
                    origin.push(None);
                    continue;
                }
                AxisSelector::Axis(axis) if axis >= kinds.len() => {
                    return Err(Error::invalid(
                        "axes",
                        "names an axis that the WCS does not have",
                    ));
                }
                AxisSelector::Axis(axis) => axis..axis + 1,
                _ => 0..kinds.len(),
            };
            for axis in selected {
                let wanted = selector == AxisSelector::Axis(axis) || selector.selects(kinds[axis]);
                if wanted && !origin.contains(&Some(axis)) {
                    origin.push(Some(axis));
                }
            }
        }
        Ok((self.extract(&origin)?, origin))
    }

    /// Call `wcssub` with distinct axis indices below `naxis`.
    fn extract(&self, origin: &[Option<usize>]) -> Result<Self, Error> {
        // SAFETY: the shim returns a constant.
        let limit = unsafe { native::wcsr_max_axes() };
        if origin.is_empty() {
            return Err(Error::invalid("axes", "selects no axis"));
        }
        let count = c_int::try_from(origin.len())
            .ok()
            .filter(|&count| count <= limit)
            .ok_or(Error::invalid(
                "axes",
                "selects more axes than WCSLIB supports",
            ))?;
        let mut numbers: Vec<c_int> = origin
            .iter()
            .map(|axis| axis.map_or(0, |axis| axis as c_int + 1))
            .collect();
        let mut output = ptr::null_mut();
        let mut error = ShimError::new();
        // SAFETY: self owns an initialized struct. numbers holds the count
        // axis numbers of the result, each in range, and the other pointers
        // refer to local values.
        let status = unsafe {
            native::wcsr_ops_sub(
                self.as_ptr(),
                count,
                numbers.as_mut_ptr(),
                &mut output,
                &mut error,
            )
        };
        check_status("wcssub", status, error)?;
        let output = NonNull::new(output).ok_or(Error::Allocation)?;
        // SAFETY: the shim returned a new struct that is not set up.
        let mut wcs = unsafe { WcsParams::from_ptr(output) }.into_wcs()?;
        wcs.set_bounds_checks(self.bounds_checks());
        Ok(wcs)
    }

    /// The WCS of the sky plane alone, for example of a cube, with its pixels.
    /// Wraps `wcssub` with `WCSSUB_CELESTIAL`.
    ///
    /// A distortion of the sky plane is kept. For the step between the plane of
    /// projection and the sky, without pixels, see [`Wcs::to_celestial`].
    ///
    /// The `CUBEFACE` axis of a quad-cube belongs to its sky plane, which then has
    /// three axes and is not a [`CelestialWcs`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] if the WCS has no celestial axes
    /// or [`CelestialWcs`] does not support them, for example with a `-TAB`
    /// lookup table or a `CUBEFACE` axis. Returns [`Error::Library`] if the
    /// sky plane is not separable from the other axes, see [`Wcs::select_axes`].
    #[doc(alias = "WCSSUB_CELESTIAL")]
    #[doc(alias = "wcssub")]
    pub fn celestial(&self) -> Result<CelestialWcs, Error> {
        if self.longitude_axis().is_none() && self.latitude_axis().is_none() {
            return Err(Error::Unsupported(Unsupported::NoCelestialAxes));
        }
        self.select_axes(&[AxisSelector::Celestial])?.0.try_into()
    }

    /// Extract the spectral axis, for example from a cube. Wraps `wcssub` with
    /// `WCSSUB_SPECTRAL`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Unsupported`] if the WCS has no spectral axis,
    /// and [`Error::Library`] if it is not separable from the other axes, see
    /// [`Wcs::select_axes`].
    #[doc(alias = "WCSSUB_SPECTRAL")]
    pub fn spectral(&self) -> Result<Self, Error> {
        if self.spectral_axis().is_none() {
            return Err(Error::Unsupported(Unsupported::NoSpectralAxis));
        }
        Ok(self.select_axes(&[AxisSelector::Spectral])?.0)
    }

    /// Longitude and latitude axis of a celestial projection.
    pub(crate) fn projected_axes(&self) -> Result<[usize; 2], Error> {
        match (self.longitude_axis(), self.latitude_axis()) {
            (Some(longitude), Some(latitude))
                // WCSLIB accepts a projection for both axes or for none.
                if axis_algorithm(self.axis_types()[longitude]) == AxisAlgorithm::Projection =>
            {
                Ok([longitude, latitude])
            }
            _ => Err(Error::Unsupported(Unsupported::NoProjection)),
        }
    }
}

mod native {
    use std::ffi::{c_char, c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_ops_cname(wcs: *const c_void, index: c_int) -> *const c_char;
        pub fn wcsr_ops_sub(
            wcs: *const c_void,
            count: c_int,
            axes: *mut c_int,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_max_axes() -> c_int;
    }
}
