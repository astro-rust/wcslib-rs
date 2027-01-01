//! Celestial coordinate transformations. Wraps `cel.h`.
//!
//! A [`Celestial`] converts between the plane of a map projection and
//! celestial longitude and latitude. It joins a
//! [`Projection`] with the rotation
//! [`EulerAngles`] that follows from the FITS keywords `CRVAL`, `LONPOLE` and
//! `LATPOLE`. The step from pixels to the plane is not part of it.
//!
//! All angles are in degrees. Points are pairs: `[x, y]` in the plane,
//! `[longitude, latitude]` on the sky and `[phi, theta]` in the native
//! coordinates of the projection.
//!
//! ```
//! use wcslib_rust::celestial::Celestial;
//! use wcslib_rust::projection::ProjectionCode;
//!
//! // A gnomonic projection centred on right ascension 83.6, declination 22.
//! let celestial = Celestial::new(ProjectionCode::Tan, [83.6, 22.0])?;
//! assert_eq!(celestial.lonpole(), 180.0);
//!
//! let points = celestial.plane_to_sky(&[[0.0, 0.0], [0.0, 1.0]])?;
//! assert_eq!(points.status, [0, 0]);
//! assert!((points.coords[0][0] - 83.6).abs() < 1e-12);
//! assert!((points.coords[1][1] - (22.0 + 1.0_f64.to_radians().atan().to_degrees())).abs() < 1e-12);
//! # Ok::<(), wcslib_rust::Error>(())
//! ```

use std::alloc::{Layout, handle_alloc_error};
use std::ffi::{c_char, c_int};
use std::fmt;
use std::ptr::{self, NonNull};

use crate::error::{Error, ErrorKind};
use crate::ffi::{self, FIELD, ShimError};
use crate::projection::{
    BoundsChecks, CHUNK, Projection, ProjectionBuilder, ProjectionCode, check_fiducial_point,
    finite_points, is_finite,
};
use crate::sphere::EulerAngles;
use crate::wcs::Wcs;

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

/// How WCSLIB used the value of `LATPOLE`.
#[doc(alias = "latpreq")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LatpoleUse {
    /// The other values determine the pole. `LATPOLE` was ignored.
    NotRequired,
    /// `LATPOLE` selected one of two valid solutions.
    Disambiguation,
    /// `LATPOLE` alone determined the latitude of the pole.
    Specification,
}

/// Settings of a [`Celestial`].
///
/// Values are checked by [`build`](Self::build).
#[derive(Debug, Clone, PartialEq)]
pub struct CelestialBuilder {
    projection: ProjectionBuilder,
    reference: [f64; 2],
    lonpole: Option<f64>,
    latpole: Option<f64>,
    phi0: Option<f64>,
    theta0: Option<f64>,
    offset: bool,
}

impl CelestialBuilder {
    /// Start with a projection and the celestial `[longitude, latitude]` of
    /// its fiducial point, the FITS keywords `CRVAL`.
    pub fn new(projection: ProjectionBuilder, reference: [f64; 2]) -> Self {
        Self {
            projection,
            reference,
            lonpole: None,
            latpole: None,
            phi0: None,
            theta0: None,
            offset: false,
        }
    }

    /// Set `LONPOLE`, the native longitude of the celestial pole.
    ///
    /// The default is φ₀ if the fiducial point has a celestial latitude of at
    /// least θ₀, otherwise φ₀ + 180. WCSLIB also reads the value 999 as a
    /// request for the default.
    pub fn lonpole(mut self, longitude: f64) -> Self {
        self.lonpole = Some(longitude);
        self
    }

    /// Set `LATPOLE`, the native latitude of the celestial pole.
    ///
    /// It matters only if the other values leave a choice, see
    /// [`Celestial::latpole_use`]. The default is 90.
    pub fn latpole(mut self, latitude: f64) -> Self {
        self.latpole = Some(latitude);
        self
    }

    /// Set the native longitude φ₀ of the fiducial point, `PVi_1` of the
    /// longitude axis. The default depends on the projection.
    pub fn phi0(mut self, longitude: f64) -> Self {
        self.phi0 = Some(longitude);
        self
    }

    /// Set the native latitude θ₀ of the fiducial point, `PVi_2` of the
    /// longitude axis. The default depends on the projection.
    pub fn theta0(mut self, latitude: f64) -> Self {
        self.theta0 = Some(latitude);
        self
    }

    /// Whether to shift the plane so that the fiducial point (φ₀, θ₀) falls
    /// on its origin, `PVi_0` of the longitude axis. The default is `false`.
    ///
    /// The shift needs both [`phi0`](Self::phi0) and
    /// [`theta0`](Self::theta0), or neither.
    pub fn offset(mut self, offset: bool) -> Self {
        self.offset = offset;
        self
    }

    /// Set up the transformation. Wraps `celini` and `celset`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for values that are not finite, out
    /// of range or contradictory, and [`Error::Library`] if WCSLIB rejects
    /// the projection parameters ([`ErrorKind::InvalidParameter`]) or finds
    /// no valid position of the pole ([`ErrorKind::InvalidTransformation`],
    /// [`ErrorKind::IllConditionedTransformation`]).
    #[doc(alias = "celini")]
    #[doc(alias = "celset")]
    pub fn build(&self) -> Result<Celestial, Error> {
        ffi::init()?;
        let projection = self.projection.settings()?;
        let settings = self.settings()?;
        let mut status = 0;
        let mut error = ShimError::new();
        // SAFETY: the settings and outputs are valid for the call.
        let native =
            unsafe { native::wcsr_cel_new(&projection, &settings, &mut status, &mut error) };
        match NonNull::new(native) {
            // SAFETY: the shim returned an owned transformation that is set up.
            Some(native) => Ok(unsafe { Celestial::from_native(native) }),
            None if status == 0 => Err(Error::Allocation),
            None => Err(library_error("celset", status, error)),
        }
    }

    fn settings(&self) -> Result<Settings, Error> {
        let [longitude, latitude] = self.reference;
        if !(longitude.is_finite() && latitude.abs() <= 90.0) {
            return Err(Error::InvalidArgument(
                "the reference needs a finite longitude and a latitude within [-90, 90] degrees",
            ));
        }
        if [self.lonpole, self.latpole]
            .into_iter()
            .flatten()
            .any(|value| !value.is_finite())
        {
            return Err(Error::InvalidArgument("LONPOLE and LATPOLE must be finite"));
        }
        check_fiducial_point(self.phi0.unwrap_or(0.0), self.theta0.unwrap_or(0.0))?;
        if self.projection.has_fiducial_point() {
            return Err(Error::InvalidArgument(
                "set the fiducial point on the celestial builder, not on its projection",
            ));
        }
        if self.offset && self.phi0.is_some() != self.theta0.is_some() {
            return Err(Error::InvalidArgument(
                "an offset needs both phi0 and theta0",
            ));
        }
        Ok(Settings {
            reference: self.reference,
            lonpole: self.lonpole.unwrap_or(0.0),
            latpole: self.latpole.unwrap_or(0.0),
            phi0: self.phi0.unwrap_or(0.0),
            theta0: self.theta0.unwrap_or(0.0),
            lonpole_given: self.lonpole.is_some().into(),
            latpole_given: self.latpole.is_some().into(),
            phi0_given: self.phi0.is_some().into(),
            theta0_given: self.theta0.is_some().into(),
            offset: self.offset.into(),
            reserved: 0,
        })
    }
}

/// Transformed points with their native coordinates and a status for each.
#[derive(Debug, Clone, PartialEq)]
pub struct CelestialPoints {
    /// Pairs in the order of the input, `[longitude, latitude]` on the sky or
    /// `[x, y]` in the plane. Invalid points hold NaN.
    pub coords: Vec<[f64; 2]>,
    /// Native `[phi, theta]` of the points. Invalid points hold NaN.
    pub native: Vec<[f64; 2]>,
    /// 0 for a valid point, 1 for an invalid one.
    pub status: Vec<u32>,
}

impl CelestialPoints {
    fn new(len: usize) -> Self {
        Self {
            coords: vec![[0.0; 2]; len],
            native: vec![[0.0; 2]; len],
            status: vec![0; len],
        }
    }
}

/// A celestial coordinate transformation that is ready to use.
///
/// Wraps `struct celprm`. See the [module documentation](self) for an
/// example. For image headers use the types at the root of the crate, which
/// also handle pixels.
///
/// A value can move to another thread. To use one in several threads, give
/// each its own [`clone`](Clone::clone).
#[doc(alias = "celprm")]
#[doc(alias = "celfree")]
pub struct Celestial {
    native: NonNull<native::Celestial>,
    info: Info,
}

// SAFETY: a celprm has no thread affinity and this value owns it alone.
unsafe impl Send for Celestial {}

impl Celestial {
    /// Set up a transformation with default parameters for the celestial
    /// `[longitude, latitude]` of the reference point.
    ///
    /// # Errors
    ///
    /// See [`CelestialBuilder::build`].
    pub fn new(code: ProjectionCode, reference: [f64; 2]) -> Result<Self, Error> {
        Self::builder(ProjectionBuilder::new(code), reference).build()
    }

    /// Take ownership of a transformation of the shim.
    ///
    /// # Safety
    ///
    /// `native` must be an owned `struct celprm` on which `celset` succeeded,
    /// for example a copy made by `wcsr_cel_copy`.
    pub(crate) unsafe fn from_native(native: NonNull<native::Celestial>) -> Self {
        let mut info = Info::default();
        // SAFETY: guaranteed by the caller, and info has the shim's layout.
        unsafe { native::wcsr_cel_info(native.as_ptr(), &mut info) };
        Self { native, info }
    }

    /// Choose parameters and options. Same as [`CelestialBuilder::new`].
    pub fn builder(projection: ProjectionBuilder, reference: [f64; 2]) -> CelestialBuilder {
        CelestialBuilder::new(projection, reference)
    }

    /// Celestial `[longitude, latitude]` of the fiducial point.
    #[doc(alias = "ref")]
    pub fn reference(&self) -> [f64; 2] {
        [self.info.reference[0], self.info.reference[1]]
    }

    /// Native longitude of the celestial pole, with the default filled in.
    #[doc(alias = "ref")]
    pub fn lonpole(&self) -> f64 {
        self.info.reference[2]
    }

    /// Native latitude of the celestial pole that is in use.
    ///
    /// This is the computed value. It can differ from the one that was set,
    /// see [`Self::latpole_use`].
    #[doc(alias = "ref")]
    pub fn latpole(&self) -> f64 {
        self.info.reference[3]
    }

    /// How WCSLIB used the given `LATPOLE`.
    #[doc(alias = "latpreq")]
    pub fn latpole_use(&self) -> LatpoleUse {
        match self.info.latpreq {
            1 => LatpoleUse::Disambiguation,
            2 => LatpoleUse::Specification,
            _ => LatpoleUse::NotRequired,
        }
    }

    /// Native `[phi, theta]` of the fiducial point.
    #[doc(alias = "phi0")]
    #[doc(alias = "theta0")]
    pub fn fiducial_point(&self) -> [f64; 2] {
        [self.info.phi0, self.info.theta0]
    }

    /// Whether the plane is shifted to put the fiducial point on its origin.
    #[doc(alias = "offset")]
    pub fn has_offset(&self) -> bool {
        self.info.offset != 0
    }

    /// The rotation between native and celestial coordinates.
    #[doc(alias = "euler")]
    pub fn euler_angles(&self) -> EulerAngles {
        EulerAngles::from_raw(self.info.euler)
    }

    /// Whether the rotation keeps the magnitude of the latitude, because the
    /// native and celestial axes coincide.
    #[doc(alias = "isolat")]
    pub fn preserves_latitude(&self) -> bool {
        self.info.isolat != 0
    }

    /// An independent copy of the projection.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if memory is short.
    #[doc(alias = "prj")]
    pub fn to_projection(&self) -> Result<Projection, Error> {
        // SAFETY: the transformation is valid. Its projection is set up, and
        // the shim returns an owned copy of it.
        unsafe {
            let native = native::wcsr_cel_projection(self.native.as_ptr());
            Projection::from_native(NonNull::new(native).ok_or(Error::Allocation)?)
        }
    }

    /// Change the bounds checks of later transformations.
    pub fn set_bounds(&mut self, bounds: BoundsChecks) {
        // SAFETY: the transformation is valid and borrowed exclusively.
        // WCSLIB allows this change without a new celset.
        unsafe { native::wcsr_cel_set_bounds(self.native.as_ptr(), bounds.bits()) };
    }

    /// Convert plane coordinates `[x, y]` to the sky. Wraps `celx2s`.
    ///
    /// Longitudes have the sign of the celestial longitude of the native
    /// pole: 0 to 360 degrees, or −360 to 0 degrees for a negative one.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB rejects the whole call. Invalid
    /// points are reported in [`CelestialPoints::status`].
    #[doc(alias = "celx2s")]
    pub fn plane_to_sky(&self, plane: &[[f64; 2]]) -> Result<CelestialPoints, Error> {
        let mut points = CelestialPoints::new(plane.len());
        self.plane_to_sky_into(
            plane,
            &mut points.coords,
            &mut points.native,
            &mut points.status,
        )?;
        Ok(points)
    }

    /// [`Self::plane_to_sky`] into existing storage.
    ///
    /// # Errors
    ///
    /// Also returns [`Error::InvalidArgument`] if the lengths differ.
    pub fn plane_to_sky_into(
        &self,
        plane: &[[f64; 2]],
        sky: &mut [[f64; 2]],
        native: &mut [[f64; 2]],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(true, plane, sky, native, status)
    }

    /// Convert celestial `[longitude, latitude]` to the plane. Wraps `cels2x`.
    ///
    /// Any longitude is accepted. A latitude outside ±90 degrees makes the
    /// point invalid. This check is the wrapper's: `cels2x` has none, and
    /// [`Projection::native_to_plane`] accepts such native latitudes.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB rejects the whole call. Invalid
    /// points are reported in [`CelestialPoints::status`].
    #[doc(alias = "cels2x")]
    pub fn sky_to_plane(&self, sky: &[[f64; 2]]) -> Result<CelestialPoints, Error> {
        let mut points = CelestialPoints::new(sky.len());
        self.sky_to_plane_into(
            sky,
            &mut points.coords,
            &mut points.native,
            &mut points.status,
        )?;
        Ok(points)
    }

    /// [`Self::sky_to_plane`] into existing storage.
    ///
    /// # Errors
    ///
    /// Also returns [`Error::InvalidArgument`] if the lengths differ.
    pub fn sky_to_plane_into(
        &self,
        sky: &[[f64; 2]],
        plane: &mut [[f64; 2]],
        native: &mut [[f64; 2]],
        status: &mut [u32],
    ) -> Result<(), Error> {
        self.transform(false, sky, plane, native, status)
    }

    fn transform(
        &self,
        to_sky: bool,
        input: &[[f64; 2]],
        output: &mut [[f64; 2]],
        native: &mut [[f64; 2]],
        status: &mut [u32],
    ) -> Result<(), Error> {
        if [output.len(), native.len(), status.len()] != [input.len(); 3] {
            return Err(Error::InvalidArgument(
                "input, output, native and status must have the same length",
            ));
        }
        let mut points = [[0.0; 2]; CHUNK];
        let mut phi = [0.0; CHUNK];
        let mut theta = [0.0; CHUNK];
        for (((input, output), native), status) in input
            .chunks(CHUNK)
            .zip(output.chunks_mut(CHUNK))
            .zip(native.chunks_mut(CHUNK))
            .zip(status.chunks_mut(CHUNK))
        {
            let mut stat = [0; CHUNK];
            finite_points(input, &mut points);
            let mut error = ShimError::new();
            // SAFETY: the transformation is valid, and no other thread can use
            // it because this type is not Sync. All arrays hold at least input.len() <= CHUNK points.
            let failure = unsafe {
                native::wcsr_cel_transform(
                    self.native.as_ptr(),
                    c_int::from(to_sky),
                    input.len() as c_int,
                    points.as_ptr().cast(),
                    phi.as_mut_ptr(),
                    theta.as_mut_ptr(),
                    output.as_mut_ptr().cast(),
                    stat.as_mut_ptr(),
                    &mut error,
                )
            };
            if failure != 0 {
                let function = if to_sky { "celx2s" } else { "cels2x" };
                return Err(library_error(function, failure, error));
            }
            for (i, input) in input.iter().enumerate() {
                let valid = stat[i] == 0
                    && is_finite(input)
                    && is_finite(&output[i])
                    && (to_sky || input[1].abs() <= 90.0);
                status[i] = u32::from(!valid);
                native[i] = [phi[i], theta[i]];
                if !valid {
                    output[i] = [f64::NAN; 2];
                    native[i] = [f64::NAN; 2];
                }
            }
        }
        Ok(())
    }

    /// WCSLIB's printout of all members, for diagnosis. Wraps `celprt`.
    ///
    /// The text contains memory addresses and changes between versions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if WCSLIB cannot allocate the text.
    #[doc(alias = "celprt")]
    pub fn describe(&self) -> Result<String, Error> {
        // SAFETY: the transformation is valid, and capture holds the print
        // lock.
        let (_, text) = ffi::capture(|| unsafe { native::wcsr_cel_print(self.native.as_ptr()) })?;
        Ok(text)
    }
}

impl Clone for Celestial {
    fn clone(&self) -> Self {
        // SAFETY: the transformation is valid. The copy shares no memory
        // with it.
        let native = unsafe { native::wcsr_cel_copy(self.native.as_ptr()) };
        let Some(native) = NonNull::new(native) else {
            handle_alloc_error(Layout::new::<Info>());
        };
        Self {
            native,
            info: self.info,
        }
    }
}

impl Drop for Celestial {
    fn drop(&mut self) {
        // SAFETY: this value owns the transformation.
        unsafe { native::wcsr_cel_free(self.native.as_ptr()) };
    }
}

impl fmt::Debug for Celestial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Celestial")
            .field("projection", &self.to_projection())
            .field("reference", &self.reference())
            .field("lonpole", &self.lonpole())
            .field("latpole", &self.latpole())
            .field("fiducial_point", &self.fiducial_point())
            .field("offset", &self.has_offset())
            .finish_non_exhaustive()
    }
}

impl Wcs {
    /// An independent copy of the celestial transformation, with the reference
    /// point, poles and rotation in use.
    ///
    /// `None` without celestial axes, and if they are linear or tabular.
    ///
    /// The fiducial point and its offset come from the parameters `PVi_0` to
    /// `PVi_2` of the longitude axis. `PVi_3` and `PVi_4` of this axis take
    /// precedence over `LONPOLE` and `LATPOLE`. Change them with
    /// [`WcsParams::set_pv`](crate::WcsParams::set_pv).
    ///
    /// ```
    /// use wcslib_rust::projection::ProjectionCode;
    /// use wcslib_rust::Wcs;
    ///
    /// # fn main() -> Result<(), wcslib_rust::Error> {
    /// let wcs = Wcs::builder(2)
    ///     .ctype(["RA---SIN", "DEC--SIN"])
    ///     .crval([83.0, 22.0])
    ///     .build()?;
    /// let celestial = wcs.to_celestial()?.unwrap();
    /// assert_eq!(celestial.reference(), [83.0, 22.0]);
    /// assert_eq!(celestial.lonpole(), 180.0);
    /// assert_eq!(celestial.fiducial_point(), [0.0, 90.0]);
    /// assert_eq!(wcs.to_projection()?.unwrap().code(), ProjectionCode::Sin);
    /// # Ok(())
    /// # }
    /// ```
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if memory is short.
    #[doc(alias = "cel")]
    pub fn to_celestial(&self) -> Result<Option<Celestial>, Error> {
        // SAFETY: self owns a struct that is set up.
        let source = unsafe { native::wcsr_get_cel(self.as_ptr()) };
        if source.is_null() {
            return Ok(None);
        }
        // SAFETY: wcsset has set up the transformation. The shim returns an
        // owned copy.
        unsafe {
            let copy = NonNull::new(native::wcsr_cel_copy(source)).ok_or(Error::Allocation)?;
            Ok(Some(Celestial::from_native(copy)))
        }
    }

    /// Rotate the celestial axes to another coordinate system. Wraps `wcsccs`.
    ///
    /// Pixels keep their position on the sky. The reference value, `LONPOLE`,
    /// `LATPOLE`, `CTYPE` and, for equatorial coordinates, `RADESYS` and
    /// `EQUINOX` change. The projection stays the same. Axis names `CNAMEi`
    /// are not updated.
    ///
    /// ```
    /// use wcslib_rust::celestial::CelestialRotation;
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
    /// pole latitude outside ±90°, an equinox of zero and names that are
    /// invalid or in the order latitude, longitude.
    /// Returns [`Error::UnsupportedHeader`] without a celestial projection, and
    /// [`Error::Library`] if the names are no celestial axis types. The WCS
    /// is unchanged after an error.
    #[doc(alias = "wcsccs")]
    pub fn change_celestial_system(
        &mut self,
        rotation: &CelestialRotation<'_>,
    ) -> Result<(), Error> {
        self.projected_axes()?;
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
        // WCSLIB would exchange the axes. It checks other names itself.
        let first = rotation.axes[0];
        if first == "DEC" || first.len() == 4 && (first.ends_with("LAT") || first.ends_with("LT")) {
            return Err(Error::InvalidArgument(
                "the axis names are not a longitude followed by a latitude",
            ));
        }
        if rotation
            .equinox
            .is_some_and(|equinox| !(equinox > 0.0 && equinox.is_finite()))
        {
            return Err(Error::InvalidArgument("the equinox is not a year"));
        }
        let names: [[c_char; 5]; 2] = [
            ffi::field_from_str(rotation.axes[0])?,
            ffi::field_from_str(rotation.axes[1])?,
        ];
        let radesys: Option<[c_char; FIELD]> =
            rotation.radesys.map(ffi::field_from_str).transpose()?;
        *self = self.changed("wcsccs", |wcs, error| {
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
        })?;
        Ok(())
    }
}

fn library_error(function: &'static str, status: c_int, error: ShimError) -> Error {
    // SAFETY: both functions accept any status and the text is static.
    let (kind, text) = unsafe {
        (
            ErrorKind::from_shim(native::wcsr_cel_kind(status)),
            ffi::status_text(native::wcsr_cel_text(status)),
        )
    };
    error
        .into_library_error(function, kind, status, &text)
        .into()
}

/// Mirrors `struct wcsr_cel_settings` in `celestial.c`.
#[repr(C)]
pub(crate) struct Settings {
    reference: [f64; 2],
    lonpole: f64,
    latpole: f64,
    phi0: f64,
    theta0: f64,
    lonpole_given: c_int,
    latpole_given: c_int,
    phi0_given: c_int,
    theta0_given: c_int,
    offset: c_int,
    reserved: c_int,
}

const _: () = assert!(size_of::<Settings>() == 6 * size_of::<f64>() + size_of::<[c_int; 6]>());

/// Mirrors `struct wcsr_cel_info` in `celestial.c`.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct Info {
    reference: [f64; 4],
    phi0: f64,
    theta0: f64,
    euler: [f64; 5],
    offset: c_int,
    latpreq: c_int,
    isolat: c_int,
    reserved: c_int,
}

const _: () = assert!(size_of::<Info>() == 11 * size_of::<f64>() + size_of::<[c_int; 4]>());

pub(crate) mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    use super::{Info, Settings, ShimError};
    use crate::projection;

    /// Opaque `struct celprm`.
    #[repr(C)]
    pub struct Celestial {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        pub fn wcsr_get_cel(wcs: *const c_void) -> *const Celestial;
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
        pub fn wcsr_cel_text(status: c_int) -> *const c_char;
        pub fn wcsr_cel_kind(status: c_int) -> c_int;
        pub fn wcsr_cel_new(
            projection: *const projection::Settings,
            settings: *const Settings,
            status: *mut c_int,
            error: *mut ShimError,
        ) -> *mut Celestial;
        pub fn wcsr_cel_copy(celestial: *const Celestial) -> *mut Celestial;
        pub fn wcsr_cel_free(celestial: *mut Celestial);
        pub fn wcsr_cel_projection(
            celestial: *const Celestial,
        ) -> *mut projection::native::Projection;
        pub fn wcsr_cel_info(celestial: *const Celestial, info: *mut Info);
        pub fn wcsr_cel_set_bounds(celestial: *mut Celestial, bounds: c_int);
        pub fn wcsr_cel_print(celestial: *const Celestial) -> c_int;
        pub fn wcsr_cel_transform(
            celestial: *mut Celestial,
            to_sky: c_int,
            count: c_int,
            input: *const c_double,
            phi: *mut c_double,
            theta: *mut c_double,
            output: *mut c_double,
            stat: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
    }
}
