#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

// Keep the native provider's WCSLIB link in the final library.
extern crate wcslib_src as _;

mod builder;
mod celestial_wcs;
mod error;
mod ffi;
mod header;
mod params;
mod wcs;

pub mod celestial;
pub mod distortion;
pub mod fix;
pub mod header_parse;
pub mod header_write;
pub mod linear;
pub mod logarithmic;
pub mod ops;
pub mod params_ext;
pub mod projection;
pub mod spectral;
pub mod sphere;
pub mod tabular;
pub mod units;

pub use builder::WcsBuilder;
pub use celestial_wcs::{CelestialWcs, CoordinateResult};
pub use error::{CoordinateError, Error, ErrorKind, LibraryError};
pub use params::{MatrixForm, PsCard, PvCard, WcsParams};
pub use wcs::{CoordinateSteps, CoordinateStepsMut, Coordinates, PixelOrigin, Wcs};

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
        bundled: cfg!(feature = "bundled"),
    }
}
