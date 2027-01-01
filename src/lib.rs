#![doc = include_str!("../README.md")]
//!
//! # WCSLIB functions that are not included
//!
//! Each module lists those of its header. Of the other headers:
//!
//! | Functions | Reason |
//! | --- | --- |
//! | `wcsini`, `wcsnpv`, `wcsnps` | use limits that are set for the whole process, `wcsinit` gets them as arguments |
//! | `wcstrim` | frees members that other functions read, to save memory |
//! | `wcssize`, `auxsize`, `wcsenq`, `wcserr_size` | report internal state of the C structs |
//! | `wcsperr`, `wcserr_prt` | print what [`Error`] shows |
//! | `wcserr_set`, `wcserr_copy`, `wcsprintf`, `wcsfprintf`, `wcsutil_*` | are for internal use by WCSLIB |
//! | `cosd`, `sind`, `sincosd`, `tand`, `acosd`, `asind`, `atand`, `atan2d` | are trigonometric functions in degrees, used inside WCSLIB |
#![warn(missing_docs)]

// Keep the native provider's WCSLIB link in the final library.
extern crate wcslib_src as _;

mod alternate;
mod builder;
mod celestial_wcs;
mod ffi;
mod flags;
mod params;
mod wcs;

pub mod axis;
#[doc(alias = "cel")]
pub mod celestial;
#[doc(alias = "wcscompare")]
pub mod compare;
pub mod coordinates;
#[doc(alias = "dis")]
pub mod distortion;
#[doc(alias = "wcserr")]
pub mod error;
#[doc(alias = "wcsfix")]
pub mod fix;
#[doc(alias = "wcshdr")]
#[doc(alias = "fitshdr")]
pub mod header;
pub mod keywords;
#[doc(alias = "lin")]
pub mod linear;
#[doc(alias = "log")]
pub mod logarithmic;
#[doc(alias = "wcsmix")]
pub mod mixed;
#[doc(alias = "prj")]
pub mod projection;
#[doc(alias = "spc")]
#[doc(alias = "spx")]
pub mod spectral;
#[doc(alias = "sph")]
pub mod sphere;
#[doc(alias = "tab")]
pub mod tabular;
#[doc(alias = "wcsunits")]
pub mod units;

pub use alternate::Alternate;
pub use axis::{Axis, AxisSelector};
pub use builder::WcsBuilder;
pub use celestial_wcs::CelestialWcs;
pub use coordinates::{Coordinates, PixelOrigin, Points, Status};
pub use error::Error;
pub use params::WcsParams;
pub use wcs::Wcs;

/// The WCSLIB that this crate uses, see [`library`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Library {
    /// Major, minor and patch number.
    pub version: (u32, u32, u32),
    /// Whether it is the one built with this crate, with the fixes listed in
    /// its `FIXES.md`. Otherwise it was installed on the system.
    pub bundled: bool,
}

/// The version and origin of the linked WCSLIB. Wraps `wcslib_version`.
///
/// ```
/// let library = wcslib_rust::library();
/// assert!(library.version >= (8, 10, 0));
/// ```
#[doc(alias = "wcslib_version")]
pub fn library() -> Library {
    let [major, minor, patch] = ffi::version().map(i32::unsigned_abs);
    Library {
        version: (major, minor, patch),
        bundled: cfg!(wcslib_bundled),
    }
}
