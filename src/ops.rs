//! Sub-images, comparison and other operations on a whole WCS. Wraps `wcs.h`.
//!
//! The methods are on [`Wcs`]. This module holds the types they use.
//!
//! | Task | Method |
//! | --- | --- |
//! | Say what each axis is | [`Wcs::axes`] |
//! | Extract, reorder or add axes | [`Wcs::sub`], [`Wcs::celestial`] |
//! | Compare two WCS | [`Wcs::compare`] |
//! | Mix pixel and world coordinates in the input | [`Wcs::solve_mixed`] |
//! | Accept points outside the domain of a projection | [`Wcs::set_bounds_checks`] |
//! | Change the spectral variable | [`Wcs::translate_spectral`] |
//! | Change the celestial coordinate system | [`Wcs::change_celestial_system`] |
//! | Print everything | [`Wcs::describe`] |
//!
//! ```
//! use wcslib_rust::ops::{AxisKind, AxisSelector};
//! use wcslib_rust::{PixelOrigin, WcsParams};
//!
//! # fn main() -> Result<(), wcslib_rust::Error> {
//! // A cube with the spectral axis first.
//! let mut params = WcsParams::new(3)?;
//! params.set_ctype(&["FREQ", "RA---TAN", "DEC--TAN"])?;
//! params.set_cunit(&["GHz", "deg", "deg"])?;
//! params.set_crval(&[1.4, 83.0, 22.0])?;
//! params.set_cdelt(&[0.001, -0.02, 0.02])?;
//! params.set_restfrq(1.42040575e9);
//! let mut cube = params.set()?;
//! assert_eq!(cube.axes()[0].kind, AxisKind::Spectral);
//! assert_eq!(cube.axes()[0].unit, "Hz");
//!
//! // The image plane, and the cube with its spectral axis last.
//! let sky = cube.celestial()?.pixel_to_world(&[[0.0, 0.0]], PixelOrigin::FitsOneBased)?;
//! assert!((sky[0].unwrap()[1] - 22.0).abs() < 1e-10);
//! let (reordered, origin) = cube.sub(&[AxisSelector::Celestial, AxisSelector::Spectral])?;
//! assert_eq!(reordered.ctype(), ["RA---TAN", "DEC--TAN", "FREQ"]);
//! assert_eq!(origin, [Some(1), Some(2), Some(0)]);
//!
//! // Frequency to optical velocity. The axis stays linear in frequency.
//! cube.translate_spectral("VOPT-F2W")?;
//! assert_eq!(cube.cunit()[0], "m/s");
//! # Ok(())
//! # }
//! ```

use std::ffi::{c_char, c_int, c_void};
use std::ptr::{self, NonNull};

use crate::celestial_wcs::CelestialWcs;
use crate::error::Error;
use crate::ffi::{self, FIELD, ShimError};
use crate::params::{WcsParams, slice};
use crate::wcs::{PixelOrigin, Wcs};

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
    /// WCSLIB works in degrees and SI units, so this can differ from
    /// `CUNITi` in the header.
    pub unit: String,
    /// The axis name `CNAMEi`. Empty if it is not given.
    pub name: String,
}

/// Choice of axes for [`Wcs::sub`].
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

/// How [`Wcs::compare`] treats the reference pixel `CRPIXj`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CrpixComparison {
    /// The values must match.
    #[default]
    Match,
    /// The values can differ by whole pixels, as for tiles of one map.
    #[doc(alias = "WCSCOMPARE_TILING")]
    Tiling,
    /// The values are ignored.
    #[doc(alias = "WCSCOMPARE_CRPIX")]
    Ignore,
}

/// What [`Wcs::compare`] looks at. The default is everything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct CompareOptions {
    /// Ignore keywords that do not change the transformation, such as
    /// `DATE-OBS` or `EQUINOX`.
    #[doc(alias = "WCSCOMPARE_ANCILLARY")]
    pub ignore_ancillary: bool,
    /// Treatment of the reference pixel.
    pub crpix: CrpixComparison,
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
            return Err(Error::InvalidArgument(
                "the search interval is outside ±90° in latitude or ±720° in longitude",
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
            Err(Error::InvalidArgument(
                "the search step is smaller than 1e-9 degrees",
            ))
        }
    }
}

/// A complete coordinate found by [`Wcs::solve_mixed`].
#[derive(Debug, Clone, PartialEq)]
pub struct MixedSolution {
    /// World coordinate, `naxis` values in the units of
    /// [`cunit`](WcsParams::cunit).
    pub world: Vec<f64>,
    /// Pixel coordinate, `naxis` values.
    pub pixel: Vec<f64>,
    /// Intermediate world coordinate, `naxis` values.
    pub intermediate: Vec<f64>,
    /// Native longitude in degrees.
    pub phi: f64,
    /// Native latitude in degrees.
    pub theta: f64,
}

/// Which points the projections reject. WCSLIB turns on all checks when it
/// sets up a WCS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[doc(alias = "bounds")]
pub struct BoundsChecks {
    /// Reject sky positions on the far, overlapped side of `AZP`, `SZP`,
    /// `TAN`, `SIN`, `ZPN` and `COP`.
    pub far_side: bool,
    /// Reject pixels outside the facets of `HPX` and `XPH`.
    pub healpix_facets: bool,
    /// Reject pixels that lead to native coordinates outside ±180° in
    /// longitude or ±90° in latitude.
    pub native_range: bool,
}

impl BoundsChecks {
    /// All checks on.
    pub const ALL: Self = Self {
        far_side: true,
        healpix_facets: true,
        native_range: true,
    };
    /// All checks off. Points without a solution are still rejected.
    pub const NONE: Self = Self {
        far_side: false,
        healpix_facets: false,
        native_range: false,
    };

    fn bits(self) -> c_int {
        c_int::from(self.far_side)
            | c_int::from(self.healpix_facets) << 1
            | c_int::from(self.native_range) << 2
    }

    fn from_bits(bits: c_int) -> Self {
        Self {
            far_side: bits & 1 != 0,
            healpix_facets: bits & 2 != 0,
            native_range: bits & 4 != 0,
        }
    }
}

impl Default for BoundsChecks {
    fn default() -> Self {
        Self::ALL
    }
}

/// A rotation from one celestial coordinate system to another, for
/// [`Wcs::change_celestial_system`].
///
/// Three angles in degrees define it. Swap the first and the last to get the
/// inverse. The constants cover equatorial and galactic coordinates. Use
/// struct update syntax to add an equinox or change a name.
///
/// WCSLIB applies the rotation only. It does not know the systems or correct
/// for aberration, precession or proper motion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CelestialRotation<'a> {
    /// Longitude in the new system of the old system's north pole.
    pub old_pole_longitude: f64,
    /// Latitude in the new system of the old system's north pole. It is also
    /// the latitude in the old system of the new system's north pole.
    pub pole_latitude: f64,
    /// Longitude in the old system of the new system's north pole.
    pub new_pole_longitude: f64,
    /// Names of the new longitude and latitude, at most four characters each,
    /// such as `["GLON", "GLAT"]` or `["RA", "DEC"]`.
    pub axes: [&'a str; 2],
    /// Reference system of new equatorial coordinates. `None` keeps the
    /// value. For other coordinates it is removed.
    pub radesys: Option<&'a str>,
    /// Equinox of new equatorial coordinates. As `radesys`.
    pub equinox: Option<f64>,
}

impl CelestialRotation<'static> {
    /// Equatorial FK4 B1950 to galactic coordinates, by definition.
    pub const FK4_TO_GALACTIC: Self = Self {
        old_pole_longitude: 123.0,
        pole_latitude: 27.4,
        new_pole_longitude: 192.25,
        axes: ["GLON", "GLAT"],
        radesys: None,
        equinox: None,
    };
    /// Equatorial FK5 J2000 to galactic coordinates.
    ///
    /// ICRS differs from FK5 by about 0.02 arcseconds.
    pub const FK5_TO_GALACTIC: Self = Self {
        old_pole_longitude: 122.931_918_568_002_6,
        pole_latitude: 27.128_251_180_856_22,
        new_pole_longitude: 192.859_481_206_534_8,
        axes: ["GLON", "GLAT"],
        radesys: None,
        equinox: None,
    };
    /// Galactic to equatorial FK5 J2000 coordinates.
    pub const GALACTIC_TO_FK5: Self = Self {
        old_pole_longitude: 192.859_481_206_534_8,
        pole_latitude: 27.128_251_180_856_22,
        new_pole_longitude: 122.931_918_568_002_6,
        axes: ["RA", "DEC"],
        radesys: Some("FK5"),
        equinox: Some(2000.0),
    };
}

/// Refuse an operation that is only right with the fixes in `FIXES.md` of
/// the bundled WCSLIB.
fn needs_fixes(needed: bool, reason: &'static str) -> Result<(), Error> {
    if needed && cfg!(not(wcslib_fixes)) {
        Err(Error::UnsupportedHeader(reason))
    } else {
        Ok(())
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
                }
            })
            .collect()
    }

    /// Whether the matrix [`pc`](WcsParams::pc) in use is the unit matrix.
    #[doc(alias = "unity")]
    pub fn is_unity(&self) -> bool {
        // SAFETY: self owns a struct that is set up.
        unsafe { native::wcsr_ops_unity(self.as_ptr()) != 0 }
    }

    /// Extract, reorder or add axes. Wraps `wcssub`.
    ///
    /// The selectors are applied in order. An axis selected twice appears
    /// once, at its first place, and a selector without a match adds nothing.
    /// The second value says for each new axis from which zero-based axis of
    /// `self` it comes, `None` for [`AxisSelector::New`].
    ///
    /// ```
    /// use wcslib_rust::WcsParams;
    /// use wcslib_rust::ops::{AxisKind, AxisSelector};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(4)?;
    /// params.set_ctype(&["GLON-CAR", "GLAT-CAR", "VRAD", "STOKES"])?;
    /// let wcs = params.set()?;
    /// let (cube, _) = wcs.sub(&[AxisSelector::Except(&[AxisKind::Stokes])])?;
    /// assert_eq!(cube.ctype(), ["GLON-CAR", "GLAT-CAR", "VRAD"]);
    /// let (swapped, _) = wcs.sub(&[AxisSelector::Axis(1), AxisSelector::Axis(0)])?;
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
    /// [`NonSeparableSubimage`](crate::ErrorKind::NonSeparableSubimage) if
    /// the selected axes depend on the others through the matrix, a table or
    /// a distortion, and with another kind if they form no valid WCS, such as
    /// a projected longitude without its latitude.
    #[doc(alias = "wcssub")]
    pub fn sub(&self, axes: &[AxisSelector<'_>]) -> Result<(Self, Vec<Option<usize>>), Error> {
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
                    return Err(Error::InvalidArgument("the WCS has no axis of this index"));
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
            return Err(Error::InvalidArgument("the selection contains no axis"));
        }
        let count = c_int::try_from(origin.len())
            .ok()
            .filter(|&count| count <= limit)
            .ok_or(Error::InvalidArgument(
                "the selection has more axes than WCSLIB supports",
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
        let mut wcs = unsafe { WcsParams::from_ptr(output) }.set()?;
        wcs.set_bounds_checks(self.bounds_checks());
        Ok(wcs)
    }

    /// Extract the plane of the sky, for example from a cube. Wraps `wcssub`
    /// with `WCSSUB_CELESTIAL`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnsupportedHeader`] if the WCS has no celestial axes
    /// or [`CelestialWcs`] does not support them, for example with a
    /// distortion or a `CUBEFACE` axis. Returns [`Error::Library`] if the
    /// sky plane is not separable from the other axes, see [`Wcs::sub`].
    #[doc(alias = "WCSSUB_CELESTIAL")]
    pub fn celestial(&self) -> Result<CelestialWcs, Error> {
        if self.longitude_axis().is_none() && self.latitude_axis().is_none() {
            return Err(Error::UnsupportedHeader("no celestial axes"));
        }
        self.sub(&[AxisSelector::Celestial])?.0.try_into()
    }

    /// Whether two WCS have the same keyword values. Wraps `wcscompare`.
    ///
    /// The values are those after setup, so `CUNIT = 'arcsec'` can equal
    /// `CUNIT = 'deg'`. Two numbers match if they differ by at most half of
    /// `tolerance`, in the unit of the keyword. A tolerance of zero asks for
    /// equal numbers.
    ///
    /// WCSLIB does not compare distortions.
    ///
    /// ```
    /// use wcslib_rust::WcsParams;
    /// use wcslib_rust::ops::{CompareOptions, CrpixComparison};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let map = WcsParams::new(2)?;
    /// let mut tile = map.clone();
    /// tile.set_crpix(&[-512.0, 0.0])?;
    /// let (map, tile) = (map.set()?, tile.set()?);
    /// assert!(!map.compare(&tile, CompareOptions::default(), 0.0)?);
    /// let same_grid = CompareOptions { crpix: CrpixComparison::Tiling, ..Default::default() };
    /// assert!(map.compare(&tile, same_grid, 0.0)?);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if the tolerance is negative, NaN
    /// or infinite.
    #[doc(alias = "wcscompare")]
    pub fn compare(
        &self,
        other: &Self,
        options: CompareOptions,
        tolerance: f64,
    ) -> Result<bool, Error> {
        if !(tolerance.is_finite() && tolerance >= 0.0) {
            return Err(Error::InvalidArgument(
                "the tolerance is negative or not finite",
            ));
        }
        let mut equal = 0;
        // SAFETY: both structs are set up and only read.
        let status = unsafe {
            native::wcsr_ops_compare(
                self.as_ptr(),
                other.as_ptr(),
                c_int::from(options.ignore_ancillary),
                c_int::from(options.crpix == CrpixComparison::Tiling),
                c_int::from(options.crpix == CrpixComparison::Ignore),
                tolerance,
                &mut equal,
            )
        };
        check_status("wcscompare", status, ShimError::new())?;
        Ok(equal != 0)
    }

    /// Find the coordinate with a given pixel coordinate element and a given
    /// celestial longitude or latitude. Wraps `wcsmix`.
    ///
    /// Typical use: where does the parallel at 30° cross the left edge of an
    /// image? `pixel_axis` is the zero-based index of the given element of
    /// the pixel coordinate and `pixel` its value. `world` holds `naxis`
    /// values in FITS axis order and the units of
    /// [`cunit`](WcsParams::cunit). Its element of the unknown celestial
    /// coordinate is ignored.
    ///
    /// WCSLIB searches in steps through the interval of `search` and returns
    /// one solution, also if there are several. This takes many evaluations
    /// of the transformation.
    ///
    /// ```
    /// use wcslib_rust::ops::{KnownCelestial, MixedSearch};
    /// use wcslib_rust::{PixelOrigin, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(2)?;
    /// params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
    /// params.set_crpix(&[100.5, 100.5])?;
    /// params.set_crval(&[45.0, 30.0])?;
    /// params.set_cdelt(&[-0.1, 0.1])?;
    /// let wcs = params.set()?;
    /// # if cfg!(wcslib_fixes) {
    /// let edge = wcs.solve_mixed(
    ///     (0, 0.5),
    ///     KnownCelestial::Latitude,
    ///     &[0.0, 30.0],
    ///     MixedSearch::new([45.0, 65.0]),
    ///     PixelOrigin::FitsOneBased,
    /// )?;
    /// assert!((edge.pixel[0] - 0.5).abs() < 1e-9);
    /// assert!((edge.world[0] - 56.45).abs() < 0.05);
    /// # }
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] if an argument does not fit the
    /// WCS or is not finite, or the search interval or step is out of range.
    /// Returns [`Error::UnsupportedHeader`] without a celestial projection or
    /// with a system library that lacks a fix. Returns [`Error::Library`]
    /// with [`NoSolution`](crate::ErrorKind::NoSolution), or with
    /// [`InvalidWorld`](crate::ErrorKind::InvalidWorld) if the search meets a
    /// position that the projection does not cover.
    #[doc(alias = "wcsmix")]
    pub fn solve_mixed(
        &self,
        (pixel_axis, pixel): (usize, f64),
        known: KnownCelestial,
        world: &[f64],
        search: MixedSearch,
        origin: PixelOrigin,
    ) -> Result<MixedSolution, Error> {
        needs_fixes(true, "mixed solutions need WCSLIB with fixes")?;
        let [longitude, latitude] = self.projected_axes()?;
        let naxis = self.naxis();
        let mut world = world.to_vec();
        if world.len() != naxis || pixel_axis >= naxis {
            return Err(Error::InvalidArgument(
                "the coordinate does not match the number of axes",
            ));
        }
        world[match known {
            KnownCelestial::Longitude => latitude,
            KnownCelestial::Latitude => longitude,
        }] = 0.0;
        if !pixel.is_finite() || !world.iter().all(|value| value.is_finite()) {
            return Err(Error::InvalidArgument("the coordinate is not finite"));
        }
        if world[latitude].abs() > 90.0 {
            return Err(Error::InvalidArgument("the latitude is outside ±90°"));
        }
        search.check(known)?;

        let offset = origin.offset();
        let mut solution = MixedSolution {
            world,
            pixel: vec![0.0; naxis],
            intermediate: vec![0.0; naxis],
            phi: 0.0,
            theta: 0.0,
        };
        solution.pixel[pixel_axis] = pixel + offset;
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
                &mut solution.phi,
                &mut solution.theta,
                solution.intermediate.as_mut_ptr(),
                solution.pixel.as_mut_ptr(),
                &mut error,
            )
        };
        check_status("wcsmix", status, error)?;
        for value in &mut solution.pixel {
            *value -= offset;
        }
        Ok(solution)
    }

    /// Longitude and latitude axis of a celestial projection.
    fn projected_axes(&self) -> Result<[usize; 2], Error> {
        match (self.longitude_axis(), self.latitude_axis()) {
            (Some(longitude), Some(latitude))
                if [longitude, latitude].iter().all(|&axis| {
                    axis_algorithm(self.axis_types()[axis]) == AxisAlgorithm::Projection
                }) =>
            {
                Ok([longitude, latitude])
            }
            _ => Err(Error::UnsupportedHeader(
                "expected a projected celestial pair",
            )),
        }
    }

    /// The bounds checks in use.
    pub fn bounds_checks(&self) -> BoundsChecks {
        // SAFETY: self owns a struct that is set up.
        BoundsChecks::from_bits(unsafe { native::wcsr_ops_get_bounds(self.as_ptr()) })
    }

    /// Choose which points the projection rejects. Wraps `wcsbchk`.
    ///
    /// The choice belongs to this value. The other operations of this module
    /// keep it, but [`WcsParams::set`] and a clone start with all checks on.
    #[doc(alias = "wcsbchk")]
    pub fn set_bounds_checks(&mut self, checks: BoundsChecks) {
        // SAFETY: self owns a struct that is set up, borrowed exclusively.
        unsafe { native::wcsr_ops_set_bounds(self.as_call_ptr(), checks.bits()) }
    }

    /// Express the spectral axis in another variable. Wraps `wcssptr`.
    ///
    /// `ctype` is a FITS spectral type such as `FREQ`, `VRAD`, `WAVE-F2W` or
    /// `VOPT-F2W`. The axis stays linear in the same basic variable, so the
    /// algorithm code must fit. Write `???` to let WCSLIB choose it, for
    /// example `VOPT-???`. [`ctype`](WcsParams::ctype) then has the result.
    /// Pixels keep their physical meaning. The unit becomes the SI unit of
    /// the new variable. `SPECSYS`, `RESTFRQ` and `RESTWAV` stay the same.
    ///
    /// ```
    /// use wcslib_rust::{PixelOrigin, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(1)?;
    /// params.set_ctype(&["FREQ"])?;
    /// params.set_crval(&[1.42e9])?;
    /// let mut wcs = params.set()?;
    /// wcs.translate_spectral("WAVE-???")?;
    /// assert_eq!(wcs.ctype(), ["WAVE-F2W"]);
    /// let wave = wcs.pixel_to_world(&[0.0], PixelOrigin::FitsOneBased)?;
    /// assert!((wave.coords[0] - 299_792_458.0 / 1.42e9).abs() < 1e-12);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for a type of more than eight
    /// characters, and [`Error::Library`] without a spectral axis, for an
    /// unknown or incompatible type, or if the translation needs a rest
    /// frequency or wavelength that is not given. Returns
    /// [`Error::UnsupportedHeader`] for a `CD` matrix with a system library
    /// that lacks a fix. The WCS is unchanged after an error.
    #[doc(alias = "wcssptr")]
    pub fn translate_spectral(&mut self, ctype: &str) -> Result<(), Error> {
        needs_fixes(
            self.cd().is_some(),
            "spectral translation with a CD matrix needs WCSLIB with fixes",
        )?;
        let mut ctype: [c_char; 9] = ffi::field_from_str(ctype)?;
        self.update("wcssptr", |wcs, error| {
            // SAFETY: wcs is set up and exclusive. ctype has nine characters
            // with its terminator.
            unsafe { native::wcsr_ops_translate_spectral(wcs, ctype.as_mut_ptr(), error) }
        })
    }

    /// Rotate the celestial axes to another coordinate system. Wraps `wcsccs`.
    ///
    /// Pixels keep their position on the sky. The reference value, `LONPOLE`,
    /// `LATPOLE`, `CTYPE` and, for equatorial coordinates, `RADESYS` and
    /// `EQUINOX` change. The projection stays the same. Axis names `CNAMEi`
    /// are not updated.
    ///
    /// ```
    /// use wcslib_rust::ops::CelestialRotation;
    /// use wcslib_rust::{PixelOrigin, WcsParams};
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let mut params = WcsParams::new(2)?;
    /// params.set_ctype(&["RA---TAN", "DEC--TAN"])?;
    /// params.set_crval(&[266.405, -28.936])?; // Center of the Galaxy, J2000
    /// let mut wcs = params.set()?;
    /// wcs.change_celestial_system(&CelestialRotation::FK5_TO_GALACTIC)?;
    /// assert_eq!(wcs.ctype(), ["GLON-TAN", "GLAT-TAN"]);
    /// let world = wcs.pixel_to_world(&[0.0, 0.0], PixelOrigin::FitsOneBased)?;
    /// assert!(world.coords[1].abs() < 0.001);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for angles that are not finite, a
    /// pole latitude outside ±90°, invalid names or an equinox of zero.
    /// Returns [`Error::UnsupportedHeader`] without a celestial projection,
    /// and with a system library that lacks a fix for `PVi_3` and `PVi_4` of
    /// the longitude axis and the `NCP` and `GLS` projections. Returns
    /// [`Error::Library`] if the names are no celestial axis types. The WCS
    /// is unchanged after an error.
    #[doc(alias = "wcsccs")]
    pub fn change_celestial_system(
        &mut self,
        rotation: &CelestialRotation<'_>,
    ) -> Result<(), Error> {
        let [longitude, _] = self.projected_axes()?;
        let angles = [
            rotation.old_pole_longitude,
            rotation.pole_latitude,
            rotation.new_pole_longitude,
        ];
        if !angles.iter().all(|angle| angle.is_finite()) || angles[1].abs() > 90.0 {
            return Err(Error::InvalidArgument(
                "the angles of the rotation are out of range",
            ));
        }
        if rotation.axes.iter().any(|name| name.is_empty()) {
            return Err(Error::InvalidArgument("a celestial axis name is empty"));
        }
        if rotation
            .equinox
            .is_some_and(|equinox| !(equinox > 0.0 && equinox.is_finite()))
        {
            return Err(Error::InvalidArgument("the equinox is not a year"));
        }
        let pole_parameters = self
            .pv()
            .iter()
            .any(|card| card.axis == longitude + 1 && matches!(card.index, 3 | 4));
        let projection = self.ctype()[longitude].get(5..8).map(str::to_owned);
        needs_fixes(
            pole_parameters || matches!(projection.as_deref(), Some("NCP" | "GLS")),
            "changing this celestial system needs WCSLIB with fixes",
        )?;
        let names: [[c_char; 5]; 2] = [
            ffi::field_from_str(rotation.axes[0])?,
            ffi::field_from_str(rotation.axes[1])?,
        ];
        let radesys: Option<[c_char; FIELD]> =
            rotation.radesys.map(ffi::field_from_str).transpose()?;
        self.update("wcsccs", |wcs, error| {
            // SAFETY: wcs is set up and exclusive. The texts are terminated,
            // and WCSLIB accepts null for no reference system.
            unsafe {
                native::wcsr_ops_change_celestial(
                    wcs,
                    angles[0],
                    angles[1],
                    angles[2],
                    names[0].as_ptr(),
                    names[1].as_ptr(),
                    radesys.as_ref().map_or(ptr::null(), |text| text.as_ptr()),
                    rotation.equinox.unwrap_or(0.0),
                    error,
                )
            }
        })
    }

    /// Run `change` on a copy that is set up, and keep the copy on success.
    /// `change` must leave it set up in bypass mode, as WCSLIB does.
    fn update(
        &mut self,
        function: &'static str,
        change: impl FnOnce(*mut c_void, &mut ShimError) -> c_int,
    ) -> Result<(), Error> {
        let mut copy = self.to_params()?.set()?;
        let mut error = ShimError::new();
        let status = change(copy.as_call_ptr(), &mut error);
        check_status(function, status, error)?;
        copy.set_bounds_checks(self.bounds_checks());
        *self = copy;
        Ok(())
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
        let (status, text) = ffi::capture(|| unsafe { native::wcsr_ops_print(self.as_ptr()) })?;
        check_status("wcsprt", status, ShimError::new())?;
        Ok(text)
    }

    /// Memory in bytes that this WCS uses in WCSLIB. Wraps `wcssize`.
    #[doc(alias = "wcssize")]
    pub fn memory_size(&self) -> usize {
        // SAFETY: self owns a struct that is set up and only read.
        usize::try_from(unsafe { native::wcsr_ops_size(self.as_ptr()) }).unwrap_or(0)
    }
}

fn check_status(function: &'static str, status: c_int, error: ShimError) -> Result<(), Error> {
    match status {
        0 => Ok(()),
        // The shim could not allocate.
        -1 => Err(Error::Allocation),
        _ => Err(ffi::wcs_error(function, status, error)),
    }
}

mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    use crate::ffi::ShimError;

    unsafe extern "C" {
        pub fn wcsr_max_axes() -> c_int;
        pub fn wcsr_ops_cname(wcs: *const c_void, index: c_int) -> *const c_char;
        pub fn wcsr_ops_unity(wcs: *const c_void) -> c_int;
        pub fn wcsr_ops_sub(
            wcs: *const c_void,
            count: c_int,
            axes: *mut c_int,
            output: *mut *mut c_void,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_ops_compare(
            a: *const c_void,
            b: *const c_void,
            ignore_ancillary: c_int,
            ignore_tiling: c_int,
            ignore_crpix: c_int,
            tolerance: c_double,
            equal: *mut c_int,
        ) -> c_int;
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
        pub fn wcsr_ops_get_bounds(wcs: *const c_void) -> c_int;
        pub fn wcsr_ops_set_bounds(wcs: *mut c_void, bounds: c_int);
        pub fn wcsr_ops_translate_spectral(
            wcs: *mut c_void,
            ctype: *mut c_char,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_ops_change_celestial(
            wcs: *mut c_void,
            lng2p1: c_double,
            lat2p1: c_double,
            lng1p2: c_double,
            lng: *const c_char,
            lat: *const c_char,
            radesys: *const c_char,
            equinox: c_double,
            error: *mut ShimError,
        ) -> c_int;
        pub fn wcsr_ops_print(wcs: *const c_void) -> c_int;
        pub fn wcsr_ops_size(wcs: *const c_void) -> c_int;
    }
}
