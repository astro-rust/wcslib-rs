//! Spherical map projections. Wraps `prj.h`.
//!
//! A [`Projection`] converts between the plane of projection and *native*
//! spherical coordinates, the longitude φ and latitude θ in the projection's
//! own system. It knows nothing about the sky: [`crate::celestial`] adds the
//! rotation to celestial coordinates.
//!
//! All 28 projections of the FITS standard are available, see
//! [`ProjectionCode`]. Points are pairs, `[x, y]` in the plane and
//! `[phi, theta]` on the sphere. Angles are in degrees. The plane is in
//! degrees too, unless [`ProjectionBuilder::r0`] changes the scale.
//!
//! ```
//! use wcslib_rust::projection::{Projection, ProjectionCode};
//!
//! let projection = Projection::new(ProjectionCode::Tan)?;
//! assert_eq!(projection.name(), "gnomonic");
//!
//! // The native pole is the tangent point. One degree away from it:
//! let plane = projection.native_to_plane(&[[90.0, 89.0]])?;
//! assert!(plane.all_valid());
//! assert!((plane.values()[0][0] - 1.0_f64.to_radians().tan().to_degrees()).abs() < 1e-12);
//!
//! // The other hemisphere has no image in a gnomonic projection.
//! let plane = projection.native_to_plane(&[[0.0, -10.0]])?;
//! assert!(!plane.status()[0].is_valid());
//! assert!(plane.values()[0][0].is_nan());
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! Projections with parameters take them from FITS `PVi_m` keywords of the
//! latitude axis:
//!
//! ```
//! use wcslib_rust::projection::{Projection, ProjectionCode};
//!
//! // Conic equal area with standard parallels at 30 and 60 degrees.
//! let projection = Projection::builder(ProjectionCode::Coe)
//!     .parameter(1, 45.0)
//!     .parameter(2, 15.0)
//!     .build()?;
//! assert!(projection.is_equiareal());
//! # Ok::<(), wcslib_rust::Error>(())
//! ```
//!
//! # Not included
//!
//! `prjsize` and `prjenq` report internal state of the C struct. `prjperr` prints
//! what [`Error`] shows. `prjbchk` is a step of the projections, which
//! [`BoundsChecks::NATIVE_RANGE`] controls.

use std::alloc::{Layout, handle_alloc_error};
use std::ffi::{c_char, c_int};
use std::fmt;
use std::ops::Range;
use std::ptr::NonNull;
use std::str::FromStr;

use crate::coordinates::{Points, Status};
use crate::error::{Error, ErrorKind};
use crate::ffi::{self, ShimError};
use crate::flags::flags;
use crate::wcs::Wcs;

/// Number of projection parameters, `PVi_0` to `PVi_29`.
#[doc(alias = "PVN")]
pub const PARAMETER_COUNT: usize = 30;

/// Radius for which the plane is in degrees.
const DEFAULT_R0: f64 = 180.0 / std::f64::consts::PI;

/// Points per call into WCSLIB.
pub(crate) const CHUNK: usize = 128;

macro_rules! projection_codes {
    ($($(#[$doc:meta])* $variant:ident $code:literal $category:ident $parameters:expr;)*) => {
        /// A map projection of the FITS standard, named by its three-letter code.
        ///
        /// [`ProjectionCode::ALL`] lists all of them. Codes parse from and
        /// format as the text used in `CTYPE`, for example `"TAN"`.
        #[doc(alias = "prj_codes")]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum ProjectionCode {
            $($(#[$doc])* $variant,)*
        }

        impl ProjectionCode {
            /// All codes, in WCSLIB's order.
            #[doc(alias = "prj_ncode")]
            pub const ALL: &'static [Self] = &[$(Self::$variant,)*];

            /// The three-letter code as used in `CTYPE`.
            pub const fn code(self) -> &'static str {
                match self { $(Self::$variant => $code,)* }
            }

            /// The family this projection belongs to.
            pub const fn category(self) -> ProjectionCategory {
                match self { $(Self::$variant => ProjectionCategory::$category,)* }
            }

            /// Indices *m* of the parameters `PVi_m` that this projection uses.
            #[doc(alias = "pvrange")]
            pub const fn parameter_range(self) -> Range<usize> {
                match self { $(Self::$variant => $parameters,)* }
            }
        }
    };
}

projection_codes! {
    /// Zenithal perspective. `PVi_1` is the distance μ of the projection
    /// point in sphere radii, `PVi_2` the tilt γ.
    #[doc(alias = "azpset")]
    #[doc(alias = "azpx2s")]
    #[doc(alias = "azps2x")]
    Azp "AZP" Zenithal 1..3;
    /// Slant zenithal perspective. `PVi_1` is the distance μ, `PVi_2` and
    /// `PVi_3` are the native longitude and latitude that map to the centre.
    #[doc(alias = "szpset")]
    #[doc(alias = "szpx2s")]
    #[doc(alias = "szps2x")]
    Szp "SZP" Zenithal 1..4;
    /// Gnomonic.
    #[doc(alias = "tanset")]
    #[doc(alias = "tanx2s")]
    #[doc(alias = "tans2x")]
    Tan "TAN" Zenithal 0..0;
    /// Stereographic.
    #[doc(alias = "stgset")]
    #[doc(alias = "stgx2s")]
    #[doc(alias = "stgs2x")]
    Stg "STG" Zenithal 0..0;
    /// Orthographic, or slant orthographic (synthesis) with `PVi_1` = ξ and
    /// `PVi_2` = η.
    #[doc(alias = "sinset")]
    #[doc(alias = "sinx2s")]
    #[doc(alias = "sins2x")]
    Sin "SIN" Zenithal 1..3;
    /// Zenithal equidistant.
    #[doc(alias = "arcset")]
    #[doc(alias = "arcx2s")]
    #[doc(alias = "arcs2x")]
    Arc "ARC" Zenithal 0..0;
    /// Zenithal polynomial with the coefficients `PVi_0` to `PVi_29`.
    #[doc(alias = "zpnset")]
    #[doc(alias = "zpnx2s")]
    #[doc(alias = "zpns2x")]
    Zpn "ZPN" Zenithal 0..30;
    /// Zenithal equal area.
    #[doc(alias = "zeaset")]
    #[doc(alias = "zeax2s")]
    #[doc(alias = "zeas2x")]
    Zea "ZEA" Zenithal 0..0;
    /// Airy. `PVi_1` is the latitude θ_b of minimum error.
    #[doc(alias = "airset")]
    #[doc(alias = "airx2s")]
    #[doc(alias = "airs2x")]
    Air "AIR" Zenithal 1..2;
    /// Cylindrical perspective. `PVi_1` is the distance μ, `PVi_2` the
    /// cylinder radius λ.
    #[doc(alias = "cypset")]
    #[doc(alias = "cypx2s")]
    #[doc(alias = "cyps2x")]
    Cyp "CYP" Cylindrical 1..3;
    /// Cylindrical equal area. `PVi_1` is the squared cosine λ of the
    /// standard parallel.
    #[doc(alias = "ceaset")]
    #[doc(alias = "ceax2s")]
    #[doc(alias = "ceas2x")]
    Cea "CEA" Cylindrical 1..2;
    /// Plate carrée.
    #[doc(alias = "carset")]
    #[doc(alias = "carx2s")]
    #[doc(alias = "cars2x")]
    Car "CAR" Cylindrical 0..0;
    /// Mercator.
    #[doc(alias = "merset")]
    #[doc(alias = "merx2s")]
    #[doc(alias = "mers2x")]
    Mer "MER" Cylindrical 0..0;
    /// Conic perspective. For all conics `PVi_1` is the mean θ_a of the
    /// standard parallels and `PVi_2` half their difference η.
    #[doc(alias = "copset")]
    #[doc(alias = "copx2s")]
    #[doc(alias = "cops2x")]
    Cop "COP" Conic 1..3;
    /// Conic equal area.
    #[doc(alias = "coeset")]
    #[doc(alias = "coex2s")]
    #[doc(alias = "coes2x")]
    Coe "COE" Conic 1..3;
    /// Conic equidistant.
    #[doc(alias = "codset")]
    #[doc(alias = "codx2s")]
    #[doc(alias = "cods2x")]
    Cod "COD" Conic 1..3;
    /// Conic orthomorphic.
    #[doc(alias = "cooset")]
    #[doc(alias = "coox2s")]
    #[doc(alias = "coos2x")]
    Coo "COO" Conic 1..3;
    /// Sanson-Flamsteed.
    #[doc(alias = "sflset")]
    #[doc(alias = "sflx2s")]
    #[doc(alias = "sfls2x")]
    Sfl "SFL" PseudoCylindrical 0..0;
    /// Parabolic.
    #[doc(alias = "parset")]
    #[doc(alias = "parx2s")]
    #[doc(alias = "pars2x")]
    Par "PAR" PseudoCylindrical 0..0;
    /// Mollweide.
    #[doc(alias = "molset")]
    #[doc(alias = "molx2s")]
    #[doc(alias = "mols2x")]
    Mol "MOL" PseudoCylindrical 0..0;
    /// Hammer-Aitoff.
    #[doc(alias = "aitset")]
    #[doc(alias = "aitx2s")]
    #[doc(alias = "aits2x")]
    Ait "AIT" Conventional 0..0;
    /// Bonne. `PVi_1` is the standard parallel θ_1. The value 0 gives the
    /// Sanson-Flamsteed projection.
    #[doc(alias = "bonset")]
    #[doc(alias = "bonx2s")]
    #[doc(alias = "bons2x")]
    Bon "BON" Polyconic 1..2;
    /// Polyconic.
    #[doc(alias = "pcoset")]
    #[doc(alias = "pcox2s")]
    #[doc(alias = "pcos2x")]
    Pco "PCO" Polyconic 0..0;
    /// Tangential spherical cube.
    #[doc(alias = "tscset")]
    #[doc(alias = "tscx2s")]
    #[doc(alias = "tscs2x")]
    Tsc "TSC" QuadCube 0..0;
    /// COBE quadrilateralized spherical cube. Its two directions are
    /// approximations that agree to about 0.04 degrees.
    #[doc(alias = "cscset")]
    #[doc(alias = "cscx2s")]
    #[doc(alias = "cscs2x")]
    Csc "CSC" QuadCube 0..0;
    /// Quadrilateralized spherical cube.
    #[doc(alias = "qscset")]
    #[doc(alias = "qscx2s")]
    #[doc(alias = "qscs2x")]
    Qsc "QSC" QuadCube 0..0;
    /// HEALPix grid. `PVi_1` is H, `PVi_2` is K.
    #[doc(alias = "hpxset")]
    #[doc(alias = "hpxx2s")]
    #[doc(alias = "hpxs2x")]
    Hpx "HPX" Healpix 1..3;
    /// HEALPix polar, the "butterfly".
    #[doc(alias = "xphset")]
    #[doc(alias = "xphx2s")]
    #[doc(alias = "xphs2x")]
    Xph "XPH" Healpix 0..0;
}

impl fmt::Display for ProjectionCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.code())
    }
}

impl FromStr for ProjectionCode {
    type Err = Error;

    /// Parse a three-letter code in capitals.
    fn from_str(code: &str) -> Result<Self, Error> {
        Self::ALL
            .iter()
            .copied()
            .find(|candidate| candidate.code() == code)
            .ok_or(Error::invalid(
                "code",
                "is not a projection of the FITS standard",
            ))
    }
}

/// Family of a projection.
#[doc(alias = "prj_categories")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ProjectionCategory {
    /// Projections onto a plane, centred on the native pole.
    #[doc(alias = "ZENITHAL")]
    Zenithal,
    /// Projections onto a cylinder.
    #[doc(alias = "CYLINDRICAL")]
    Cylindrical,
    /// Straight parallels with a scale that varies with latitude.
    #[doc(alias = "PSEUDOCYLINDRICAL")]
    PseudoCylindrical,
    /// Hammer-Aitoff.
    #[doc(alias = "CONVENTIONAL")]
    Conventional,
    /// Projections onto a cone.
    #[doc(alias = "CONIC")]
    Conic,
    /// Bonne's and the polyconic projection.
    #[doc(alias = "POLYCONIC")]
    Polyconic,
    /// Projections onto the six faces of a cube.
    #[doc(alias = "QUADCUBE")]
    QuadCube,
    /// HEALPix projections.
    #[doc(alias = "HEALPIX")]
    Healpix,
}

flags! {
    /// Which points WCSLIB rejects during a transformation. All checks are on by
    /// default.
    ///
    /// ```
    /// use wcslib_rust::projection::BoundsChecks;
    ///
    /// let checks = BoundsChecks::ALL.without(BoundsChecks::NATIVE_RANGE);
    /// assert!(checks.contains(BoundsChecks::FAR_SIDE));
    /// ```
    #[doc(alias = "bounds")]
    pub struct BoundsChecks;

    /// Reject native coordinates on the far, overlapped side of `AZP`, `SZP`,
    /// `TAN`, `SIN`, `ZPN` and `COP`.
    FAR_SIDE = 0,
    /// Reject plane coordinates outside the facets of `HPX` and `XPH`.
    HEALPIX_FACETS = 1,
    /// Reject plane coordinates that lead to native coordinates outside
    /// −180° to 180° in longitude or −90° to 90° in latitude.
    #[doc(alias = "prjbchk")]
    NATIVE_RANGE = 2,
    ;
    /// No checks. Points without a solution are still rejected.
    NONE = 0,
    /// All checks.
    ALL = 0b111,
}

impl BoundsChecks {
    /// The `bounds` member of `struct prjprm`.
    pub(crate) fn bits(self) -> c_int {
        self.0.cast_signed()
    }

    pub(crate) fn from_bits(bits: c_int) -> Self {
        Self(bits.cast_unsigned() & Self::ALL.0)
    }
}

impl Default for BoundsChecks {
    fn default() -> Self {
        Self::ALL
    }
}

/// Settings of a [`Projection`], or of the projection in a
/// [`Celestial`](crate::celestial::Celestial).
///
/// Values are checked by [`build`](Self::build).
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectionBuilder {
    code: ProjectionCode,
    parameters: Vec<(usize, f64)>,
    r0: Option<f64>,
    fiducial_point: Option<[f64; 2]>,
    bounds: BoundsChecks,
}

impl ProjectionBuilder {
    /// Start with the defaults for `code`.
    pub fn new(code: ProjectionCode) -> Self {
        Self {
            code,
            parameters: Vec::new(),
            r0: None,
            fiducial_point: None,
            bounds: BoundsChecks::ALL,
        }
    }

    /// Set the projection parameter with index `m`, the FITS keyword `PVi_m`
    /// of the latitude axis. A repeated index replaces the earlier value.
    ///
    /// [`ProjectionCode::parameter_range`] gives the valid indices.
    #[doc(alias = "pv")]
    pub fn parameter(mut self, m: usize, value: f64) -> Self {
        self.parameters.push((m, value));
        self
    }

    /// Set the radius of the generating sphere, a scale factor of the plane.
    ///
    /// The default 180/π gives plane coordinates in degrees, as FITS
    /// requires.
    pub fn r0(mut self, radius: f64) -> Self {
        self.r0 = Some(radius);
        self
    }

    /// Shift the plane so that `[phi, theta]` falls on its origin.
    ///
    /// Without this call the origin is the projection's own reference point.
    #[doc(alias = "phi0")]
    #[doc(alias = "theta0")]
    pub fn fiducial_point(mut self, native: [f64; 2]) -> Self {
        self.fiducial_point = Some(native);
        self
    }

    /// Choose the bounds checks.
    pub fn bounds_checks(mut self, bounds: BoundsChecks) -> Self {
        self.bounds = bounds;
        self
    }

    /// Set up the projection. Wraps `prjini` and `prjset`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidArgument`] for a parameter that the projection
    /// does not use or a value that is not finite or not supported, and
    /// [`Error::Library`] if WCSLIB rejects the parameter values.
    #[doc(alias = "prjini")]
    #[doc(alias = "prjset")]
    pub fn build(&self) -> Result<Projection, Error> {
        ffi::init()?;
        let settings = self.settings()?;
        let mut status = 0;
        let mut error = ShimError::new();
        // SAFETY: the settings and outputs are valid for the call.
        let native = unsafe { native::wcsr_prj_new(&settings, &mut status, &mut error) };
        match NonNull::new(native) {
            // SAFETY: the shim returned an owned projection that is set up.
            Some(native) => unsafe { Projection::from_native(native) },
            None if status == 0 => Err(Error::Allocation),
            None => Err(library_error("prjset", status, error)),
        }
    }

    pub(crate) fn has_fiducial_point(&self) -> bool {
        self.fiducial_point.is_some()
    }

    /// Checked settings in the layout of the shim.
    pub(crate) fn settings(&self) -> Result<Settings, Error> {
        let mut settings = Settings {
            r0: 0.0,
            pv: [0.0; PARAMETER_COUNT],
            phi0: 0.0,
            theta0: 0.0,
            pv_given: 0,
            fiducial_given: 0,
            bounds: self.bounds.bits(),
            code: ffi::field_from_str("code", self.code.code())?,
        };
        for &(m, value) in &self.parameters {
            if !self.code.parameter_range().contains(&m) {
                return Err(Error::invalid(
                    "parameter",
                    "has an index that the projection does not use",
                ));
            }
            if !value.is_finite() {
                return Err(Error::invalid("parameter", "needs a finite value"));
            }
            settings.pv[m] = value;
            settings.pv_given |= 1 << m;
        }
        if let Some(radius) = self.r0 {
            if !(radius.is_finite() && radius > 0.0) {
                return Err(Error::invalid("r0", "must be positive and finite"));
            }
            // Zero selects the default, for which WCSLIB has exact factors.
            settings.r0 = if radius == DEFAULT_R0 { 0.0 } else { radius };
        }
        if let Some([phi, theta]) = self.fiducial_point {
            check_fiducial_point(phi, theta)?;
            settings.phi0 = phi;
            settings.theta0 = theta;
            settings.fiducial_given = 1;
        }
        Ok(settings)
    }
}

/// Reject native coordinates that cannot be a reference point.
pub(crate) fn check_fiducial_point(phi: f64, theta: f64) -> Result<(), Error> {
    if phi.is_finite() && theta.abs() <= 90.0 {
        Ok(())
    } else {
        Err(Error::invalid(
            "fiducial_point",
            "needs a finite longitude and a latitude within [-90, 90] degrees",
        ))
    }
}

/// A map projection that is ready to use.
///
/// Wraps `struct prjprm`. See the [module documentation](self) for examples.
///
/// A value can move to another thread. To use one in several threads, give
/// each its own [`clone`](Clone::clone).
#[doc(alias = "prjprm")]
#[doc(alias = "prjfree")]
pub struct Projection {
    native: NonNull<native::Projection>,
    code: ProjectionCode,
    category: ProjectionCategory,
    name: String,
    info: Info,
}

// SAFETY: a prjprm has no thread affinity and this value owns it alone.
unsafe impl Send for Projection {}

impl Projection {
    /// Set up a projection with default parameters.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] for the projections that need parameters:
    /// `ZPN`, `BON` and the conics. Use [`Self::builder`] for these.
    pub fn new(code: ProjectionCode) -> Result<Self, Error> {
        Self::builder(code).build()
    }

    /// Choose parameters and options. Same as [`ProjectionBuilder::new`].
    pub fn builder(code: ProjectionCode) -> ProjectionBuilder {
        ProjectionBuilder::new(code)
    }

    /// Take ownership of a projection of the shim.
    ///
    /// # Safety
    ///
    /// `native` must be an owned projection on which `prjset` succeeded.
    pub(crate) unsafe fn from_native(native: NonNull<native::Projection>) -> Result<Self, Error> {
        let mut info = Info::default();
        // SAFETY: guaranteed by the caller, and info has the shim's layout.
        unsafe { native::wcsr_prj_info(native.as_ptr(), &mut info) };
        let code = ffi::string_from_field(&info.code).parse();
        let category = match info.category {
            1 => Ok(ProjectionCategory::Zenithal),
            2 => Ok(ProjectionCategory::Cylindrical),
            3 => Ok(ProjectionCategory::PseudoCylindrical),
            4 => Ok(ProjectionCategory::Conventional),
            5 => Ok(ProjectionCategory::Conic),
            6 => Ok(ProjectionCategory::Polyconic),
            7 => Ok(ProjectionCategory::QuadCube),
            8 => Ok(ProjectionCategory::Healpix),
            _ => Err(Error::invalid("code", "has an unknown category")),
        };
        match (code, category) {
            (Ok(code), Ok(category)) => Ok(Self {
                native,
                code,
                category,
                name: ffi::string_from_field(&info.name),
                info,
            }),
            (Err(error), _) | (_, Err(error)) => {
                // SAFETY: the projection is owned and not used again.
                unsafe { native::wcsr_prj_free(native.as_ptr()) };
                Err(error)
            }
        }
    }

    /// The projection code.
    ///
    /// `BON` with `PVi_1` = 0 reports `SFL`, to which it is equal.
    pub fn code(&self) -> ProjectionCode {
        self.code
    }

    /// WCSLIB's long name, for example `"gnomonic"`.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The family of the projection.
    pub fn category(&self) -> ProjectionCategory {
        self.category
    }

    /// The parameter `PVi_m` with defaults filled in, or `None` if the
    /// projection does not use this index.
    #[doc(alias = "pv")]
    pub fn parameter(&self, m: usize) -> Option<f64> {
        if !self.parameter_range().contains(&m) || m >= PARAMETER_COUNT {
            return None;
        }
        // SAFETY: the projection is valid and m is inside its array.
        Some(unsafe { native::wcsr_prj_pv(self.native.as_ptr(), m as c_int) })
    }

    /// Indices of the parameters that the projection uses.
    #[doc(alias = "pvrange")]
    pub fn parameter_range(&self) -> Range<usize> {
        // WCSLIB packs 100 times the first index plus the count.
        let packed = usize::try_from(self.info.pvrange).unwrap_or(0);
        packed / 100..packed / 100 + packed % 100
    }

    /// Radius of the generating sphere, 180/π by default.
    pub fn r0(&self) -> f64 {
        self.info.r0
    }

    /// Native `[phi, theta]` of the origin of the plane.
    #[doc(alias = "phi0")]
    #[doc(alias = "theta0")]
    pub fn fiducial_point(&self) -> [f64; 2] {
        [self.info.phi0, self.info.theta0]
    }

    /// Shift `[x0, y0]` that puts the fiducial point on the origin.
    #[doc(alias = "x0")]
    #[doc(alias = "y0")]
    pub fn offset(&self) -> [f64; 2] {
        [self.info.x0, self.info.y0]
    }

    /// Whether this is a radially symmetric zenithal projection.
    #[doc(alias = "simplezen")]
    pub fn is_simple_zenithal(&self) -> bool {
        self.info.simplezen != 0
    }

    /// Whether the projection preserves areas.
    #[doc(alias = "equiareal")]
    pub fn is_equiareal(&self) -> bool {
        self.info.equiareal != 0
    }

    /// Whether the projection preserves angles.
    #[doc(alias = "conformal")]
    pub fn is_conformal(&self) -> bool {
        self.info.conformal != 0
    }

    /// Whether the whole sphere fits into a finite map without overlap.
    #[doc(alias = "global")]
    pub fn is_global(&self) -> bool {
        self.info.global != 0
    }

    /// Whether the projection diverges in latitude.
    #[doc(alias = "divergent")]
    pub fn is_divergent(&self) -> bool {
        self.info.divergent != 0
    }

    /// The active bounds checks.
    pub fn bounds_checks(&self) -> BoundsChecks {
        BoundsChecks::from_bits(self.info.bounds)
    }

    /// Change the bounds checks of later transformations.
    pub fn set_bounds_checks(&mut self, bounds: BoundsChecks) {
        self.info.bounds = bounds.bits();
        // SAFETY: the projection is valid and borrowed exclusively. WCSLIB
        // allows this change without a new prjset.
        unsafe { native::wcsr_prj_set_bounds(self.native.as_ptr(), self.info.bounds) };
    }

    /// Convert plane coordinates `[x, y]` to native `[phi, theta]` in degrees.
    /// Wraps `prjx2s`.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if the projection cannot be inverted at
    /// all, which happens for `ZPN` with a constant polynomial.
    #[doc(alias = "prjx2s")]
    pub fn plane_to_native(&self, plane: &[[f64; 2]]) -> Result<Points, Error> {
        let mut points = Points::new(plane.len());
        let (values, status) = points.slices();
        self.plane_to_native_into(plane, values, status)?;
        Ok(points)
    }

    /// [`Self::plane_to_native`] into existing storage.
    ///
    /// # Errors
    ///
    /// Also returns [`Error::InvalidArgument`] if the lengths differ.
    pub fn plane_to_native_into(
        &self,
        plane: &[[f64; 2]],
        native: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(true, plane, native, status)
    }

    /// Convert native `[phi, theta]` in degrees to plane coordinates `[x, y]`.
    /// Wraps `prjs2x`.
    ///
    /// Any longitude is accepted. As `prj.h` documents, the latitude is not
    /// checked to be within ±90 degrees: a value outside gives the result of
    /// the projection formula if there is one. With
    /// [`BoundsChecks::NATIVE_RANGE`] off, [`Self::plane_to_native`] can
    /// return such latitudes, and this method converts them back.
    /// [`Celestial::sky_to_plane`](crate::celestial::Celestial::sky_to_plane)
    /// rejects them, because there the latitude belongs to a point on the sky.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Library`] if WCSLIB rejects the whole call.
    #[doc(alias = "prjs2x")]
    pub fn native_to_plane(&self, native: &[[f64; 2]]) -> Result<Points, Error> {
        let mut points = Points::new(native.len());
        let (values, status) = points.slices();
        self.native_to_plane_into(native, values, status)?;
        Ok(points)
    }

    /// [`Self::native_to_plane`] into existing storage.
    ///
    /// # Errors
    ///
    /// Also returns [`Error::InvalidArgument`] if the lengths differ.
    pub fn native_to_plane_into(
        &self,
        native: &[[f64; 2]],
        plane: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        self.transform(false, native, plane, status)
    }

    fn transform(
        &self,
        to_native: bool,
        input: &[[f64; 2]],
        output: &mut [[f64; 2]],
        status: &mut [Status],
    ) -> Result<(), Error> {
        if output.len() != input.len() || status.len() != input.len() {
            return Err(Error::invalid(
                "output",
                "does not match the length of the input",
            ));
        }
        let mut points = [[0.0; 2]; CHUNK];
        for ((input, output), status) in input
            .chunks(CHUNK)
            .zip(output.chunks_mut(CHUNK))
            .zip(status.chunks_mut(CHUNK))
        {
            let mut stat = [0; CHUNK];
            finite_points(input, &mut points);
            let mut error = ShimError::new();
            // SAFETY: the projection is valid, and no other thread can use it
            // because this type is not Sync. All arrays hold at least input.len() <= CHUNK points.
            let failure = unsafe {
                native::wcsr_prj_transform(
                    self.native.as_ptr(),
                    c_int::from(to_native),
                    input.len() as c_int,
                    points.as_ptr().cast(),
                    output.as_mut_ptr().cast(),
                    stat.as_mut_ptr(),
                    &mut error,
                )
            };
            if failure != 0 {
                let function = if to_native { "prjx2s" } else { "prjs2x" };
                return Err(library_error(function, failure, error));
            }
            for (((input, output), status), stat) in input.iter().zip(output).zip(status).zip(stat)
            {
                *status = point_status(input, output, stat);
                if !status.is_valid() {
                    *output = [f64::NAN; 2];
                }
            }
        }
        Ok(())
    }

    /// WCSLIB's printout of all members, for diagnosis. Wraps `prjprt`.
    ///
    /// The text contains memory addresses and changes between versions.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if WCSLIB cannot allocate the text.
    #[doc(alias = "prjprt")]
    pub fn describe(&self) -> Result<String, Error> {
        // SAFETY: the projection is valid, and capture holds the print lock.
        let (_, text) = ffi::describe(|| unsafe { native::wcsr_prj_print(self.native.as_ptr()) })?;
        Ok(text)
    }
}

impl Clone for Projection {
    fn clone(&self) -> Self {
        // SAFETY: the projection is valid. The copy shares no memory with it.
        let native = unsafe { native::wcsr_prj_copy(self.native.as_ptr()) };
        let Some(native) = NonNull::new(native) else {
            handle_alloc_error(Layout::new::<Info>());
        };
        Self {
            native,
            code: self.code,
            category: self.category,
            name: self.name.clone(),
            info: self.info,
        }
    }
}

impl Drop for Projection {
    fn drop(&mut self) {
        // SAFETY: this value owns the projection.
        unsafe { native::wcsr_prj_free(self.native.as_ptr()) };
    }
}

impl fmt::Debug for Projection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parameters: Vec<_> = self
            .parameter_range()
            .filter_map(|m| self.parameter(m))
            .collect();
        f.debug_struct("Projection")
            .field("code", &self.code)
            .field("parameters", &parameters)
            .field("r0", &self.r0())
            .field("fiducial_point", &self.fiducial_point())
            .field("offset", &self.offset())
            .field("bounds", &self.bounds_checks())
            .finish_non_exhaustive()
    }
}

/// Whether both coordinates are finite.
pub(crate) fn is_finite(point: &[f64; 2]) -> bool {
    point[0].is_finite() && point[1].is_finite()
}

/// Status of a transformed point. WCSLIB rejects points as a whole.
pub(crate) fn point_status(input: &[f64; 2], output: &[f64; 2], stat: c_int) -> Status {
    let status = Status::of_input(input);
    if !status.is_valid() {
        status
    } else if stat != 0 {
        Status::from_wcslib(0b11)
    } else {
        Status::of_output(output)
    }
}

/// Copy `input`, with zeros for points that are not finite. The caller marks
/// these as invalid afterwards.
pub(crate) fn finite_points(input: &[[f64; 2]], points: &mut [[f64; 2]; CHUNK]) {
    for (point, input) in points.iter_mut().zip(input) {
        *point = if is_finite(input) { *input } else { [0.0; 2] };
    }
}

impl Wcs {
    /// An independent copy of the map projection, with its name, properties
    /// and parameters.
    ///
    /// `None` without celestial axes, and if they are linear or tabular.
    ///
    /// # Errors
    ///
    /// Returns [`Error::Allocation`] if memory is short.
    #[doc(alias = "prj")]
    pub fn to_projection(&self) -> Result<Option<Projection>, Error> {
        // SAFETY: self owns a struct that is set up.
        let source = unsafe { native::wcsr_get_prj(self.as_ptr()) };
        if source.is_null() {
            return Ok(None);
        }
        // SAFETY: the projection is set up. The shim returns an owned copy.
        unsafe {
            let copy = NonNull::new(native::wcsr_prj_copy(source)).ok_or(Error::Allocation)?;
            Projection::from_native(copy).map(Some)
        }
    }
}

fn library_error(function: &'static str, status: c_int, error: ShimError) -> Error {
    // SAFETY: both functions accept any status and the text is static.
    let (kind, text) = unsafe {
        (
            ErrorKind::from_shim(native::wcsr_prj_kind(status)),
            ffi::status_text(native::wcsr_prj_text(status)),
        )
    };
    error
        .into_library_error(function, kind, status, &text)
        .into()
}

/// Mirrors `struct wcsr_prj_settings` in `projection.h`.
#[repr(C)]
pub(crate) struct Settings {
    r0: f64,
    pv: [f64; PARAMETER_COUNT],
    phi0: f64,
    theta0: f64,
    pv_given: u32,
    fiducial_given: c_int,
    bounds: c_int,
    code: [c_char; 4],
}

const _: () = assert!(size_of::<Settings>() == 33 * size_of::<f64>() + size_of::<[c_int; 4]>());

/// Mirrors `struct wcsr_prj_info` in `projection.c`.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Info {
    r0: f64,
    phi0: f64,
    theta0: f64,
    x0: f64,
    y0: f64,
    category: c_int,
    pvrange: c_int,
    simplezen: c_int,
    equiareal: c_int,
    conformal: c_int,
    global: c_int,
    divergent: c_int,
    bounds: c_int,
    name: [c_char; 40],
    code: [c_char; 8],
}

const _: () = assert!(size_of::<Info>() == 5 * size_of::<f64>() + size_of::<[c_int; 8]>() + 48);

impl Default for Info {
    fn default() -> Self {
        Self {
            r0: 0.0,
            phi0: 0.0,
            theta0: 0.0,
            x0: 0.0,
            y0: 0.0,
            category: 0,
            pvrange: 0,
            simplezen: 0,
            equiareal: 0,
            conformal: 0,
            global: 0,
            divergent: 0,
            bounds: 0,
            name: [0; 40],
            code: [0; 8],
        }
    }
}

pub(crate) mod native {
    use std::ffi::{c_char, c_double, c_int, c_void};

    use super::{Info, Settings, ShimError};

    /// Opaque `struct prjprm`.
    #[repr(C)]
    pub struct Projection {
        _private: [u8; 0],
    }

    unsafe extern "C" {
        #[cfg(test)]
        pub fn wcsr_prj_code_count() -> c_int;
        #[cfg(test)]
        pub fn wcsr_prj_code(index: c_int) -> *const c_char;
        pub fn wcsr_get_prj(wcs: *const c_void) -> *const Projection;
        pub fn wcsr_prj_text(status: c_int) -> *const c_char;
        pub fn wcsr_prj_kind(status: c_int) -> c_int;
        pub fn wcsr_prj_new(
            settings: *const Settings,
            status: *mut c_int,
            error: *mut ShimError,
        ) -> *mut Projection;
        pub fn wcsr_prj_copy(projection: *const Projection) -> *mut Projection;
        pub fn wcsr_prj_free(projection: *mut Projection);
        pub fn wcsr_prj_info(projection: *const Projection, info: *mut Info);
        pub fn wcsr_prj_pv(projection: *const Projection, index: c_int) -> c_double;
        pub fn wcsr_prj_set_bounds(projection: *mut Projection, bounds: c_int);
        pub fn wcsr_prj_print(projection: *const Projection) -> c_int;
        pub fn wcsr_prj_transform(
            projection: *mut Projection,
            to_native: c_int,
            count: c_int,
            input: *const c_double,
            output: *mut c_double,
            stat: *mut c_int,
            error: *mut ShimError,
        ) -> c_int;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Rust table of codes must agree with the linked library.
    #[test]
    fn codes_match_wcslib() {
        // SAFETY: the shim returns static strings for indices below the count.
        let codes: Vec<String> = unsafe {
            (0..native::wcsr_prj_code_count())
                .map(|index| ffi::status_text(native::wcsr_prj_code(index)))
                .collect()
        };
        assert_eq!(
            codes,
            ProjectionCode::ALL
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
        );
    }
}
