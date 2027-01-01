#![doc = include_str!("../README.md")]
#![warn(missing_docs)]

// Keep the native provider's WCSLIB link in the final library.
extern crate wcslib_src as _;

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

pub use celestial_wcs::{CelestialWcs, CoordinateResult};
pub use error::{CoordinateError, Error, ErrorKind, LibraryError};
pub use params::{MatrixForm, PsCard, PvCard, WcsParams};
pub use wcs::{CoordinateSteps, CoordinateStepsMut, Coordinates, PixelOrigin, Wcs};

/// The version of the linked WCSLIB as `[major, minor, patch]`. Wraps `wcslib_version`.
pub fn wcslib_version() -> [i32; 3] {
    ffi::version()
}
